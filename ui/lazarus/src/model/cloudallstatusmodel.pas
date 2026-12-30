unit cloudallstatusmodel;

{$mode objfpc}{$H+}

interface

uses
  SysUtils;

const
  // Keep in sync with VERSION / Cargo.toml.
  CLOUDALL_VERSION = '0.1.0';
  CLOUDALL_PROTOCOL_VERSION = '1.0';

type
  TCloudAllConnectionState = (csDisconnected, csConnecting, csHandshaking, csConnected);

  { Thread-safe snapshot of the daemon status shown by the UI. }
  TCloudAllStatus = record
    Connection: TCloudAllConnectionState;
    DaemonVersion: string;
    ProtocolVersion: string;
    OverallState: string;
    Pairs: Integer;
    PendingOps: Integer;
    ConflictsOpen: Integer;
    ActiveTransfers: Integer;
    UpBps: Int64;
    DownBps: Int64;
    LastError: string;
    UpdatedAt: TDateTime;
  end;

function ConnectionStateText(State: TCloudAllConnectionState): string;
function FormatRate(Bps: Int64): string;

implementation

function ConnectionStateText(State: TCloudAllConnectionState): string;
begin
  case State of
    csDisconnected: Result := 'Disconnected';
    csConnecting: Result := 'Connecting';
    csHandshaking: Result := 'Handshaking';
    csConnected: Result := 'Connected';
  end;
end;

function FormatRate(Bps: Int64): string;
begin
  if Bps >= 1024 * 1024 then
    Result := Format('%.1f MiB/s', [Bps / (1024 * 1024)])
  else if Bps >= 1024 then
    Result := Format('%.1f KiB/s', [Bps / 1024])
  else
    Result := Format('%d B/s', [Bps]);
end;

end.
