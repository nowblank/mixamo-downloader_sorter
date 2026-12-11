@echo off
title Mixamo Downloader - Undo sorting
chcp 65001 >nul
cd /d "%~dp0"
set "TARGET=%~1"
if not defined TARGET (
    echo Moves sorted animations back into rig_XX\Animations and _GIF.
    echo.
    echo Drag your download folder ^(the one with rig_65 and _GIF^) into this window and press Enter.
    echo Or just press Enter to use the app's own Animations folder.
    set /p "TARGET=Folder: "
)
if defined TARGET set "TARGET=%TARGET:"=%"
if defined TARGET (node scripts\sort-animations.mjs "%TARGET%" --undo) else (node scripts\sort-animations.mjs --undo)
echo.
pause
