unit cloudallmainform;

{$mode objfpc}{$H+}

interface

uses
  Classes, SysUtils, Forms, Controls, StdCtrls, ExtCtrls, Menus, Graphics,
  cloudallstatusmodel, cloudallipcclient;

type
  TMainForm = class(TForm)
  private
    FConnectionLabel: TLabel;
    FStatusMemo: TMemo;
    FEventsLabel: TLabel;
    FEventMemo: TMemo;
    FRefreshButton: TButton;
    FTrayIcon: TTrayIcon;
    FTrayMenu: TPopupMenu;
    FTimer: TTimer;
    FClient: TCloudAllIpcClient;
    FQuitRequested: Boolean;

    procedure BuildUi;
    procedure BuildTray;
    procedure FormCloseHandler(Sender: TObject; var CloseAction: TCloseAction);
    procedure TimerTick(Sender: TObject);
    procedure RefreshButtonClick(Sender: TObject);
    procedure TrayOpenClick(Sender: TObject);
    procedure TrayQuitClick(Sender: TObject);
    procedure ShowFromTray;
    procedure DrainEvents;
    procedure UpdateStatusDisplay(const Status: TCloudAllStatus);
  public
    constructor Create(TheOwner: TComponent); override;
    destructor Destroy; override;
  end;

var
  MainForm: TMainForm;

implementation

function OrDash(const S: string): string;
begin
  if S = '' then
    Result := '-'
  else
    Result := S;
end;

constructor TMainForm.Create(TheOwner: TComponent);
begin
  inherited Create(TheOwner);
  FQuitRequested := False;
  BuildUi;
  BuildTray;
  OnClose := @FormCloseHandler;

  FClient := TCloudAllIpcClient.Create;

  FTimer := TTimer.Create(Self);
  FTimer.Interval := 250;
  FTimer.OnTimer := @TimerTick;
  FTimer.Enabled := True;
end;

destructor TMainForm.Destroy;
begin
  if FTimer <> nil then
    FTimer.Enabled := False;
  FreeAndNil(FClient);
  inherited Destroy;
end;

procedure TMainForm.BuildUi;
begin
  Caption := 'CloudAll';
  Width := 640;
  Height := 460;
  Position := poScreenCenter;

  FConnectionLabel := TLabel.Create(Self);
  FConnectionLabel.Parent := Self;
  FConnectionLabel.Left := 12;
  FConnectionLabel.Top := 12;
  FConnectionLabel.Caption := 'cloudalld: Disconnected';
  FConnectionLabel.Font.Style := [fsBold];

  FStatusMemo := TMemo.Create(Self);
  FStatusMemo.Parent := Self;
  FStatusMemo.Left := 12;
  FStatusMemo.Top := 36;
  FStatusMemo.Width := ClientWidth - 24;
  FStatusMemo.Height := 130;
  FStatusMemo.ReadOnly := True;
  FStatusMemo.ScrollBars := ssAutoVertical;
  FStatusMemo.Anchors := [akLeft, akTop, akRight];
  FStatusMemo.Text := 'Waiting for cloudalld on local IPC...';

  FEventsLabel := TLabel.Create(Self);
  FEventsLabel.Parent := Self;
  FEventsLabel.Left := 12;
  FEventsLabel.Top := 178;
  FEventsLabel.Caption := 'Events';

  FEventMemo := TMemo.Create(Self);
  FEventMemo.Parent := Self;
  FEventMemo.Left := 12;
  FEventMemo.Top := 198;
  FEventMemo.Width := ClientWidth - 24;
  FEventMemo.Height := ClientHeight - 250;
  if FEventMemo.Height < 80 then
    FEventMemo.Height := 80;
  FEventMemo.ReadOnly := True;
  FEventMemo.ScrollBars := ssAutoVertical;
  FEventMemo.Anchors := [akLeft, akTop, akRight, akBottom];

  FRefreshButton := TButton.Create(Self);
  FRefreshButton.Parent := Self;
  FRefreshButton.Left := 12;
  FRefreshButton.Top := ClientHeight - 40;
  FRefreshButton.Width := 110;
  FRefreshButton.Caption := 'Refresh now';
  FRefreshButton.Anchors := [akLeft, akBottom];
  FRefreshButton.OnClick := @RefreshButtonClick;
end;

procedure TMainForm.BuildTray;
var
  OpenItem, QuitItem: TMenuItem;
begin
  FTrayMenu := TPopupMenu.Create(Self);

  OpenItem := TMenuItem.Create(FTrayMenu);
  OpenItem.Caption := 'Open CloudAll';
  OpenItem.OnClick := @TrayOpenClick;
  FTrayMenu.Items.Add(OpenItem);

  QuitItem := TMenuItem.Create(FTrayMenu);
  QuitItem.Caption := 'Quit';
  QuitItem.OnClick := @TrayQuitClick;
  FTrayMenu.Items.Add(QuitItem);

  FTrayIcon := TTrayIcon.Create(Self);
  FTrayIcon.PopupMenu := FTrayMenu;
  FTrayIcon.Hint := 'CloudAll';
  FTrayIcon.Icon := Application.Icon;
  FTrayIcon.OnClick := @TrayOpenClick;
  FTrayIcon.Visible := True;
end;

procedure TMainForm.FormCloseHandler(Sender: TObject; var CloseAction: TCloseAction);
begin
  if FQuitRequested then
  begin
    if FTrayIcon <> nil then
      FTrayIcon.Visible := False;
    CloseAction := caFree;
  end
  else
  begin
    { Closing the window only hides it; cloudalld keeps syncing. }
    CloseAction := caHide;
    Hide;
  end;
end;

procedure TMainForm.TimerTick(Sender: TObject);
begin
  if FClient = nil then Exit;
  UpdateStatusDisplay(FClient.Snapshot);
  DrainEvents;
end;

procedure TMainForm.RefreshButtonClick(Sender: TObject);
begin
  if FClient <> nil then
    FClient.RequestRefresh;
end;

procedure TMainForm.TrayOpenClick(Sender: TObject);
begin
  ShowFromTray;
end;

procedure TMainForm.TrayQuitClick(Sender: TObject);
begin
  FQuitRequested := True;
  if FTrayIcon <> nil then
    FTrayIcon.Visible := False;
  Close;
end;

procedure TMainForm.ShowFromTray;
begin
  Show;
  if WindowState = wsMinimized then
    WindowState := wsNormal;
  BringToFront;
end;

procedure TMainForm.DrainEvents;
var
  Events: TStringList;
  I, P: Integer;
  Line, Kind, Payload: string;
begin
  Events := FClient.TakeEvents;
  try
    for I := 0 to Events.Count - 1 do
    begin
      Line := Events[I];
      P := Pos(#9, Line);
      if P > 0 then
      begin
        Kind := Copy(Line, 1, P - 1);
        Payload := Copy(Line, P + 1, Length(Line));
      end
      else
      begin
        Kind := Line;
        Payload := '';
      end;

      if Length(Payload) > 300 then
        Payload := Copy(Payload, 1, 300) + '...';
      FEventMemo.Lines.Add('[' + Kind + '] ' + Payload);
    end;
    while FEventMemo.Lines.Count > 200 do
      FEventMemo.Lines.Delete(0);
  finally
    Events.Free;
  end;
end;

procedure TMainForm.UpdateStatusDisplay(const Status: TCloudAllStatus);
var
  Lines: TStringList;
begin
  FConnectionLabel.Caption := 'cloudalld: ' + ConnectionStateText(Status.Connection);

  Lines := TStringList.Create;
  try
    if Status.Connection = csConnected then
    begin
      Lines.Add('Daemon version: ' + OrDash(Status.DaemonVersion));
      Lines.Add('Protocol version: ' + OrDash(Status.ProtocolVersion));
      Lines.Add('Overall state: ' + OrDash(Status.OverallState));
      Lines.Add(Format('Pairs: %d   Pending ops: %d   Conflicts: %d   Transfers: %d',
        [Status.Pairs, Status.PendingOps, Status.ConflictsOpen, Status.ActiveTransfers]));
      Lines.Add(Format('Throughput: up %s, down %s',
        [FormatRate(Status.UpBps), FormatRate(Status.DownBps)]));
      if Status.LastError <> '' then
        Lines.Add('Last error: ' + Status.LastError);
    end
    else
    begin
      Lines.Add('Waiting for cloudalld on local IPC...');
      if Status.LastError <> '' then
        Lines.Add('Reason: ' + Status.LastError);
    end;
    FStatusMemo.Lines.Assign(Lines);
  finally
    Lines.Free;
  end;
end;

end.
