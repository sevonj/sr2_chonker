# SR2 Chonker

Saints Row 2 city map editor  
Map editor built in Godot game engine. Not particularly useful in its current state.

## Supported:
- World objects: View (brokenly)
- World collision: View (barely and very brokenly)
- World lights: View/Edit/Add/Remove

![image](https://github.com/user-attachments/assets/fd5d3db6-71ce-471d-a597-8d7654ac050b)

## Quick guide

This tool supports the PC version of the game.

Tips:

- You can just drop a `chunk_pc` file into the window to open it.
- Controls loosely follow Blender

Controls:

- Rotate camera: MMB drag
- Move camera: Shift+MMB drag
- Focus on selection: F
- Move selection: G
- Rotate selection: R
- Add: Shift+A
- Duplicate: Shift+D
- Copy selected light values: Ctrl+C
- Paste selected light values: Ctrl+V

## Development

If someone really wants to bother, contributions are welcome.

### AI Disclosure and Policy

Since 2026, the project contains a large amount of AI-generated code.

Contributions require disclosure and competent human oversight.

### Directories

- [./project](./project) - Editor project directory
- [./libgodotsr2](./libgodotsr2) - Editor source code (a Rust [GDExtension](https://docs.godotengine.org/en/stable/tutorials/scripting/gdextension/what_is_gdextension.html))

### Building

**Requirements:**

- [Godot 4.8](https://godotengine.org/)
- [Rust programming language](https://www.rust-lang.org/)

**Steps:**

1. Build the Rust source.
   - Run `cargo build` in project/libgodorsr2
   - Use `--release` flag to make it release build.
2. Export godot project like normal or run it in the editor.

<sub><sup>(Volition pls share documentation)</sup></sub>  
<sub><sup>(rip)</sup></sub>
