unit cloudallipcclient;

{$mode objfpc}{$H+}

{ Local IPC client for cloudalld.
  Speaks versioned NDJSON JSON-RPC 2.0 over the Unix domain socket:
    $XDG_RUNTIME_DIR/cloudall/syncd.sock
    (fallback ~/.local/share/cloudall/syncd.sock)
  The socket is read on this TThread; UI code polls Snapshot/TakeEvents from
  the main thread and never performs I/O itself.
  See docs/TECHNICAL_DESIGN.md sections 8 and 10. }

interface

uses
  Classes, SysUtils, SyncObjs, fpjson, cloudallstatusmodel;

type
  TCloudAllIpcClient = class(TThread)
  private
    FSocket: LongInt;
    FLock: TCriticalSection;
    FStatus: TCloudAllStatus;
    FEvents: TStringList;
    FReadBuffer: string;
    FNextId: Integer;
    FStopRequested: Boolean;
    FRefreshRequested: Boolean;
    FHandshakePending: Boolean;
    FHandshakeFailed: Boolean;
    FHandshakeError: string;
    FSocketPath: string;

    procedure ApplyConnectionState(State: TCloudAllConnectionState; const ErrorMsg: string);
    function IsStopRequested: Boolean;
    procedure QueueEvent(const Kind, Payload: string);
    function ConsumeRefreshRequest: Boolean;

    function OpenSocket(out ErrorMsg: string): Boolean;
    procedure CloseSocket;
    function SendAll(const Data: string): Boolean;
    function SendRequest(const Method: string; Params: TJSONObject): Boolean;
    function SendInitialize: Boolean;
    procedure RequestStatus;
    function WaitReadable(TimeoutMs: Integer): Boolean;
    function PumpOnce(TimeoutMs: Integer): Boolean;
    procedure HandleLine(const Line: string);
    procedure HandleResponse(Obj: TJSONObject);
    function RunSession: Boolean;
    procedure SleepInterruptible(Ms: Integer);
  protected
    procedure Execute; override;
  public
    constructor Create;
    destructor Destroy; override;

    { Ask the worker to send status.get on its next loop iteration. Safe from the UI thread. }
    procedure RequestRefresh;

    { Copy of the latest status snapshot. Safe from the UI thread. }
    function Snapshot: TCloudAllStatus;

    { Returns and clears queued push events. Caller owns the returned list. }
    function TakeEvents: TStringList;

    property SocketPath: string read FSocketPath;
  end;

implementation

uses
  jsonparser
  {$IFDEF UNIX}, BaseUnix, Sockets{$ENDIF};

{ --- JSON helpers -------------------------------------------------------- }

function JsonStr(Data: TJSONData; const Name, Default: string): string;
var
  Child: TJSONData;
begin
  Result := Default;
  if (Data = nil) or not (Data is TJSONObject) then Exit;
  Child := TJSONObject(Data).Find(Name);
  if (Child <> nil) and (Child.JSONType = jtString) then
    Result := Child.AsString;
end;

function JsonInt(Data: TJSONData; const Name: string; Default: Int64): Int64;
var
  Child: TJSONData;
begin
  Result := Default;
  if (Data = nil) or not (Data is TJSONObject) then Exit;
  Child := TJSONObject(Data).Find(Name);
  if (Child <> nil) and (Child is TJSONNumber) then
    Result := Child.AsInt64;
end;

function ClientPlatformName: string;
begin
{$IFDEF WINDOWS}
  Result := 'windows';
{$ELSE}
  {$IFDEF DARWIN}
  Result := 'macos';
  {$ELSE}
  Result := 'linux';
  {$ENDIF}
{$ENDIF}
end;

function ResolveSocketPath: string;
var
  Dir, Home: string;
begin
{$IFDEF WINDOWS}
  // Windows named-pipe transport (\\.\pipe\cloudall-syncd-<sid>) is not
  // implemented yet in this first slice.
  Result := '';
{$ELSE}
  Dir := GetEnvironmentVariable('XDG_RUNTIME_DIR');
  if Dir <> '' then
    Result := IncludeTrailingPathDelimiter(Dir) + 'cloudall' + PathDelim + 'syncd.sock'
  else
  begin
    Home := GetEnvironmentVariable('HOME');
    Result := IncludeTrailingPathDelimiter(Home) + '.local' + PathDelim +
      'share' + PathDelim + 'cloudall' + PathDelim + 'syncd.sock';
  end;
{$ENDIF}
end;

{$IFDEF UNIX}
const
  CLOUDALL_AF_UNIX = 1;
  CLOUDALL_SOCK_STREAM = 1;
  {$IFDEF DARWIN}
  CLOUDALL_SUN_PATH_LEN = 104;
  {$ELSE}
  CLOUDALL_SUN_PATH_LEN = 108;
  {$ENDIF}

type
  TCloudAllUnixAddr = packed record
    sun_family: {$IFDEF DARWIN}Byte{$ELSE}Word{$ENDIF};
    sun_path: array[0..CLOUDALL_SUN_PATH_LEN - 1] of AnsiChar;
  end;
{$ENDIF}

{ --- TCloudAllIpcClient -------------------------------------------------- }

constructor TCloudAllIpcClient.Create;
begin
  inherited Create(True);
  FreeOnTerminate := False;
  FLock := TCriticalSection.Create;
  FSocket := -1;
  FEvents := TStringList.Create;
  FNextId := 0;
  FStopRequested := False;
  FRefreshRequested := False;
  FHandshakePending := False;
  FHandshakeFailed := False;
  FSocketPath := ResolveSocketPath;
  FStatus.Connection := csDisconnected;
  FStatus.DaemonVersion := '';
  FStatus.ProtocolVersion := '';
  FStatus.OverallState := '';
  FStatus.Pairs := 0;
  FStatus.PendingOps := 0;
  FStatus.ConflictsOpen := 0;
  FStatus.ActiveTransfers := 0;
  FStatus.UpBps := 0;
  FStatus.DownBps := 0;
  FStatus.LastError := '';
  FStatus.UpdatedAt := Now;
  Start;
end;

destructor TCloudAllIpcClient.Destroy;
begin
  FLock.Enter;
  try
    FStopRequested := True;
  finally
    FLock.Leave;
  end;
  Terminate;
  WaitFor;
  FreeAndNil(FEvents);
  FLock.Free;
  inherited Destroy;
end;

procedure TCloudAllIpcClient.RequestRefresh;
begin
  FLock.Enter;
  try
    FRefreshRequested := True;
  finally
    FLock.Leave;
  end;
end;

function TCloudAllIpcClient.Snapshot: TCloudAllStatus;
begin
  FLock.Enter;
  try
    Result := FStatus;
  finally
    FLock.Leave;
  end;
end;

function TCloudAllIpcClient.TakeEvents: TStringList;
begin
  FLock.Enter;
  try
    Result := FEvents;
    FEvents := TStringList.Create;
  finally
    FLock.Leave;
  end;
end;

procedure TCloudAllIpcClient.QueueEvent(const Kind, Payload: string);
begin
  FLock.Enter;
  try
    if FEvents.Count >= 500 then
      FEvents.Delete(0);
    FEvents.Add(Kind + #9 + Payload);
  finally
    FLock.Leave;
  end;
end;

function TCloudAllIpcClient.IsStopRequested: Boolean;
begin
  FLock.Enter;
  try
    Result := FStopRequested;
  finally
    FLock.Leave;
  end;
end;

function TCloudAllIpcClient.ConsumeRefreshRequest: Boolean;
begin
  FLock.Enter;
  try
    Result := FRefreshRequested;
    FRefreshRequested := False;
  finally
    FLock.Leave;
  end;
end;

procedure TCloudAllIpcClient.ApplyConnectionState(State: TCloudAllConnectionState;
  const ErrorMsg: string);
begin
  FLock.Enter;
  try
    FStatus.Connection := State;
    if ErrorMsg <> '' then
      FStatus.LastError := ErrorMsg
    else if State = csConnected then
      FStatus.LastError := '';
    FStatus.UpdatedAt := Now;
  finally
    FLock.Leave;
  end;
end;

function TCloudAllIpcClient.OpenSocket(out ErrorMsg: string): Boolean;
{$IFDEF WINDOWS}
begin
  ErrorMsg := 'Windows named-pipe IPC transport is not implemented yet';
  Result := False;
end;
{$ELSE}
var
  Addr: TCloudAllUnixAddr;
  Path: string;
  I: Integer;
begin
  Result := False;
  ErrorMsg := '';
  Path := FSocketPath;
  if Path = '' then
  begin
    ErrorMsg := 'Could not resolve the local IPC socket path';
    Exit;
  end;
  if Length(Path) > CLOUDALL_SUN_PATH_LEN - 1 then
  begin
    ErrorMsg := 'IPC socket path is too long: ' + Path;
    Exit;
  end;

  FSocket := fpSocket(CLOUDALL_AF_UNIX, CLOUDALL_SOCK_STREAM, 0);
  if FSocket < 0 then
  begin
    ErrorMsg := 'Could not create a local socket';
    Exit;
  end;

  FillChar(Addr, SizeOf(Addr), 0);
  Addr.sun_family := CLOUDALL_AF_UNIX;
  for I := 1 to Length(Path) do
    Addr.sun_path[I - 1] := Path[I];
  Addr.sun_path[Length(Path)] := #0;

  if fpConnect(FSocket, @Addr, SizeOf(Addr)) <> 0 then
  begin
    CloseSocket;
    ErrorMsg := 'Could not connect to ' + Path + ' (is cloudalld running?)';
    Exit;
  end;

  Result := True;
end;
{$ENDIF}

procedure TCloudAllIpcClient.CloseSocket;
begin
{$IFDEF UNIX}
  if FSocket >= 0 then
  begin
    fpClose(FSocket);
    FSocket := -1;
  end;
{$ELSE}
  FSocket := -1;
{$ENDIF}
end;

function TCloudAllIpcClient.SendAll(const Data: string): Boolean;
var
  Sent, Total, N: Integer;
begin
  Result := False;
{$IFDEF UNIX}
  if FSocket < 0 then Exit;
  Total := Length(Data);
  Sent := 0;
  while Sent < Total do
  begin
    N := fpWrite(FSocket, Data[Sent + 1], Total - Sent);
    if N <= 0 then Exit;
    Inc(Sent, N);
  end;
  Result := True;
{$ELSE}
  if Data = '' then Result := True;
{$ENDIF}
end;

function TCloudAllIpcClient.SendRequest(const Method: string; Params: TJSONObject): Boolean;
var
  Req: TJSONObject;
  Line: string;
begin
  Result := False;
  Req := TJSONObject.Create;
  try
    Req.Add('jsonrpc', '2.0');
    Req.Add('id', FNextId);
    Req.Add('method', Method);
    if Params <> nil then
      Req.Add('params', Params);
    Line := Req.AsJSON + #10;
  finally
    Req.Free; // also frees Params
  end;
  Inc(FNextId);
  Result := SendAll(Line);
end;

function TCloudAllIpcClient.SendInitialize: Boolean;
var
  Params, Client: TJSONObject;
begin
  Params := TJSONObject.Create;
  Params.Add('protocol_version', CLOUDALL_PROTOCOL_VERSION);
  Client := TJSONObject.Create;
  Client.Add('name', 'CloudAll-GUI');
  Client.Add('version', CLOUDALL_VERSION);
  Client.Add('platform', ClientPlatformName);
  Params.Add('client', Client);
  Result := SendRequest('initialize', Params);
end;

procedure TCloudAllIpcClient.RequestStatus;
begin
  SendRequest('status.get', nil);
end;

function TCloudAllIpcClient.WaitReadable(TimeoutMs: Integer): Boolean;
{$IFDEF UNIX}
var
  Fds: TFDSet;
  Tv: TTimeVal;
begin
  fpFD_ZERO(Fds);
  fpFD_SET(FSocket, Fds);
  Tv.tv_sec := TimeoutMs div 1000;
  Tv.tv_usec := (TimeoutMs mod 1000) * 1000;
  Result := fpSelect(FSocket + 1, @Fds, nil, nil, @Tv) > 0;
end;
{$ELSE}
begin
  Result := False;
end;
{$ENDIF}

function TCloudAllIpcClient.PumpOnce(TimeoutMs: Integer): Boolean;
{$IFDEF UNIX}
var
  Buf: array[0..4095] of Byte;
  N, P: Integer;
  Chunk, Line: string;
begin
  Result := True;
  if not WaitReadable(TimeoutMs) then Exit;
  N := fpRead(FSocket, Buf, SizeOf(Buf));
  if N <= 0 then
  begin
    Result := False;
    Exit;
  end;
  SetLength(Chunk, N);
  Move(Buf[0], Chunk[1], N);
  FReadBuffer := FReadBuffer + Chunk;
  P := Pos(#10, FReadBuffer);
  while P > 0 do
  begin
    Line := Copy(FReadBuffer, 1, P - 1);
    Delete(FReadBuffer, 1, P);
    if (Length(Line) > 0) and (Line[Length(Line)] = #13) then
      Delete(Line, Length(Line), 1);
    if Line <> '' then
      HandleLine(Line);
    P := Pos(#10, FReadBuffer);
  end;
end;
{$ELSE}
begin
  Result := False;
end;
{$ENDIF}

procedure TCloudAllIpcClient.HandleLine(const Line: string);
var
  Data: TJSONData;
  Obj: TJSONObject;
  Child: TJSONData;
  RpcMethod: string;
begin
  try
    Data := GetJSON(Line);
  except
    on E: Exception do
    begin
      QueueEvent('protocol.error', E.Message);
      Exit;
    end;
  end;
  try
    if not (Data is TJSONObject) then Exit;
    Obj := TJSONObject(Data);
    Child := Obj.Find('method');
    if Child <> nil then
    begin
      RpcMethod := Child.AsString;
      QueueEvent(RpcMethod, Line);
      Exit;
    end;
    HandleResponse(Obj);
  finally
    Data.Free;
  end;
end;

procedure TCloudAllIpcClient.HandleResponse(Obj: TJSONObject);
var
  ErrObj, ResultObj, Child, DaemonObj, PairsArr, TotalsObj, PairObj: TJSONData;
  ErrorCode: Int64;
  ErrorMsg: string;
  PairCount, Pending, Conflicts, Transfers: Integer;
  Up, Down: Int64;
  I: Integer;
  OverallState: string;
begin
  ErrObj := Obj.Find('error');
  if (ErrObj <> nil) and (ErrObj is TJSONObject) then
  begin
    ErrorCode := JsonInt(ErrObj, 'code', -1);
    ErrorMsg := JsonStr(ErrObj, 'message', 'Unknown error');
    if FHandshakePending then
    begin
      FHandshakeFailed := True;
      FHandshakeError := Format('cloudalld rejected the handshake (%d): %s',
        [ErrorCode, ErrorMsg]);
    end
    else
      QueueEvent('rpc.error', Format('%d %s', [ErrorCode, ErrorMsg]));
    Exit;
  end;

  ResultObj := Obj.Find('result');
  if (ResultObj = nil) or not (ResultObj is TJSONObject) then Exit;

  { initialize response: carries daemon info and protocol_version. }
  DaemonObj := TJSONObject(ResultObj).Find('daemon');
  if (DaemonObj <> nil) and (DaemonObj is TJSONObject) then
  begin
    FLock.Enter;
    try
      FStatus.ProtocolVersion := JsonStr(ResultObj, 'protocol_version', CLOUDALL_PROTOCOL_VERSION);
      FStatus.DaemonVersion := JsonStr(DaemonObj, 'version', '');
    finally
      FLock.Leave;
    end;
    FHandshakePending := False;
  end;

  { status.get response. }
  Child := TJSONObject(ResultObj).Find('overall_state');
  if Child <> nil then
  begin
    OverallState := JsonStr(ResultObj, 'overall_state', '');
    PairCount := 0;
    Pending := 0;
    Conflicts := 0;
    PairsArr := TJSONObject(ResultObj).Find('pairs');
    if (PairsArr <> nil) and (PairsArr is TJSONArray) then
    begin
      PairCount := TJSONArray(PairsArr).Count;
      for I := 0 to PairCount - 1 do
      begin
        PairObj := TJSONArray(PairsArr).Items[I];
        if (PairObj <> nil) and (PairObj is TJSONObject) then
        begin
          Inc(Pending, JsonInt(PairObj, 'pending_ops', 0));
          Inc(Conflicts, JsonInt(PairObj, 'conflicts_open', 0));
        end;
      end;
    end;
    Up := 0;
    Down := 0;
    Transfers := 0;
    TotalsObj := TJSONObject(ResultObj).Find('totals');
    if (TotalsObj <> nil) and (TotalsObj is TJSONObject) then
    begin
      Up := JsonInt(TotalsObj, 'up_bps', 0);
      Down := JsonInt(TotalsObj, 'down_bps', 0);
      Transfers := JsonInt(TotalsObj, 'active_transfers', 0);
    end;

    FLock.Enter;
    try
      FStatus.OverallState := OverallState;
      FStatus.Pairs := PairCount;
      FStatus.PendingOps := Pending;
      FStatus.ConflictsOpen := Conflicts;
      FStatus.ActiveTransfers := Transfers;
      FStatus.UpBps := Up;
      FStatus.DownBps := Down;
      FStatus.UpdatedAt := Now;
    finally
      FLock.Leave;
    end;
  end;
end;

function TCloudAllIpcClient.RunSession: Boolean;
var
  HandshakeStart, LastPoll: TDateTime;
  WasConnected: Boolean;
begin
  Result := False;
  WasConnected := False;
  FReadBuffer := '';
  FHandshakePending := True;
  FHandshakeFailed := False;
  FHandshakeError := '';

  if not SendInitialize then
  begin
    ApplyConnectionState(csDisconnected, 'Could not send initialize request');
    Exit;
  end;

  HandshakeStart := Now;
  LastPoll := Now;

  while not Terminated and not IsStopRequested do
  begin
    if not PumpOnce(200) then
    begin
      if WasConnected then
        ApplyConnectionState(csDisconnected, 'Connection to cloudalld was lost')
      else
        ApplyConnectionState(csDisconnected, 'cloudalld closed the connection');
      Break;
    end;

    if FHandshakeFailed then
    begin
      ApplyConnectionState(csDisconnected, FHandshakeError);
      Break;
    end;

    if FHandshakePending then
    begin
      if (Now - HandshakeStart) * 86400 > 5 then
      begin
        ApplyConnectionState(csDisconnected, 'Timed out waiting for cloudalld handshake');
        Break;
      end;
      Continue;
    end;

    if not WasConnected then
    begin
      WasConnected := True;
      ApplyConnectionState(csConnected, '');
      LastPoll := Now;
    end;

    if ConsumeRefreshRequest or ((Now - LastPoll) * 86400 >= 2) then
    begin
      RequestStatus;
      LastPoll := Now;
    end;
  end;

  Result := WasConnected;
end;

procedure TCloudAllIpcClient.SleepInterruptible(Ms: Integer);
var
  Remaining: Integer;
begin
  Remaining := Ms;
  while (Remaining > 0) and not Terminated and not IsStopRequested do
  begin
    Sleep(100);
    Dec(Remaining, 100);
  end;
end;

procedure TCloudAllIpcClient.Execute;
var
  Backoff: Integer;
  ErrorText: string;
begin
  Backoff := 1000;
  while not Terminated and not IsStopRequested do
  begin
    ApplyConnectionState(csConnecting, 'Connecting to cloudalld...');
    if OpenSocket(ErrorText) then
    begin
      ApplyConnectionState(csHandshaking, '');
      if RunSession then
      begin
        CloseSocket;
        Backoff := 1000;
        SleepInterruptible(Backoff);
        Continue;
      end;
      CloseSocket;
    end
    else
      ApplyConnectionState(csDisconnected, ErrorText);

    if Terminated or IsStopRequested then Break;
    SleepInterruptible(Backoff);
    Backoff := Backoff * 2;
    if Backoff > 30000 then
      Backoff := 30000;
  end;
  CloseSocket;
  ApplyConnectionState(csDisconnected, '');
end;

end.
