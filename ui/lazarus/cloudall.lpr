program cloudall;

{$mode objfpc}{$H+}

uses
  {$ifdef unix}cthreads,{$endif}
  Interfaces, Forms, mainform;

begin
  Application.Initialize;
  Application.CreateForm(TMainForm, MainForm);
  Application.Run;
end.
