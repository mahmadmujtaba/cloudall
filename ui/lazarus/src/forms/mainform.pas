unit mainform;

{$mode objfpc}{$H+}

interface

uses
  Classes, SysUtils, Forms, StdCtrls;

type
  TMainForm = class(TForm)
  private
    FStatus: TLabel;
  public
    constructor Create(TheOwner: TComponent); override;
  end;

var
  MainForm: TMainForm;

implementation

constructor TMainForm.Create(TheOwner: TComponent);
begin
  inherited Create(TheOwner);
  Caption := 'CloudAll';
  Width := 480;
  Height := 240;
  Position := poScreenCenter;

  FStatus := TLabel.Create(Self);
  FStatus.Parent := Self;
  FStatus.AutoSize := True;
  FStatus.Left := 12;
  FStatus.Top := 12;
  FStatus.Caption := 'CloudAll GUI scaffold - see docs/TECHNICAL_DESIGN.md section 10.';
end;

end.
