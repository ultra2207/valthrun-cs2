@echo off
REM Launch script for valthrun-cs2 with HumanMoveMouse integration

cd /d "%~dp0.."

REM Check if Python bridge exists
if not exist "human_mouse_bridge.py" (
    echo Error: human_mouse_bridge.py not found in project root
    pause
    exit /b 1
)

REM Check if HumanMoveMouse is installed
python -c "import humanmouse" >nul 2>&1
if %errorlevel% neq 0 (
    echo Warning: HumanMoveMouse not found. Using fallback trajectory generation.
    echo To install: pip install HumanMoveMouse
)

REM Launch valthrun-cs2
echo Starting valthrun-cs2 with HumanMoveMouse integration...
target\release\controller.exe %*