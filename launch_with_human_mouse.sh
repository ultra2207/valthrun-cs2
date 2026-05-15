#!/bin/bash
# Launch script for valthrun-cs2 with HumanMoveMouse integration

# Set working directory to the project root
cd "$(dirname "$0")/.."

# Ensure Python bridge is available
if [ ! -f "human_mouse_bridge.py" ]; then
    echo "Error: human_mouse_bridge.py not found in project root"
    exit 1
fi

# Check if HumanMoveMouse is installed
python -c "import humanmouse" 2>/dev/null
if [ $? -ne 0 ]; then
    echo "Warning: HumanMoveMouse not found. Using fallback trajectory generation."
    echo "To install: pip install HumanMoveMouse"
fi

# Launch valthrun-cs2
echo "Starting valthrun-cs2 with HumanMoveMouse integration..."
exec ./target/release/controller "$@"