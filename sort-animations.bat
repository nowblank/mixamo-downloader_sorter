@echo off
title Mixamo Downloader - Sort animations into folders
chcp 65001 >nul
cd /d "%~dp0"
set "TARGET=%~1"
if not defined TARGET (
    echo Sorts your downloaded animations into category folders, like Weapons\Rifle\Reload.
    echo Packs stay where they are. You can undo it with undo-sort-animations.bat.
    echo.
    echo Drag your download folder ^(the one with rig_65 and _GIF^) into this window and press Enter.
    echo Or just press Enter to use the app's own Animations folder.
    set /p "TARGET=Folder: "
)
if defined TARGET set "TARGET=%TARGET:"=%"
if defined TARGET (node scripts\sort-animations.mjs "%TARGET%") else (node scripts\sort-animations.mjs)
echo.
pause
