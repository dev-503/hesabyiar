Add-Type -AssemblyName System.Drawing
$exe = 'H:\hesabyar\src-tauri\target\release\hesabyar.exe'
$ico = [System.Drawing.Icon]::ExtractAssociatedIcon($exe)
$bmp = $ico.ToBitmap()
$bmp.Save('H:\hesabyar\tools\exe_icon.png', [System.Drawing.Imaging.ImageFormat]::Png)
Write-Output ("saved " + $bmp.Width + "x" + $bmp.Height)
