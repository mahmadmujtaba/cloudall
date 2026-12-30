program cloudall;

{$mode objfpc}{$H+}

uses
  {$ifdef unix}cthreads,{$endif}
  Interfaces, Forms, cloudallmainform;

begin
  Application.Initialize;
  Application.CreateForm(TMainForm, MainForm);
  Application.Run;
end.
