# Controls and Camera

This page covers keyboard and mouse controls, controllers, the in-game F10 editor, camera options, post-processing toggles and photo mode.

## Native keyboard and mouse

KOELSCH includes 1:1 raw mouse aiming, context-aware on-foot, driving, boat and aircraft controls, native game actions and PC keyboard key-cap, Xbox or PlayStation prompts.

Native actions include:

- `H` headlights
- `G` quick throw or detonate
- `X` swap camera shoulder
- `Ctrl` underwater dive
- `RMB` drive-by aim without braking
- Scroll-wheel weapon switching
- 0 ms minigame right-stick detection

With multiple controllers connected, Auto checks for duplicate input from remapping software. This can delay PlayStation buttons and triggers by about 16 ms. Two simultaneous button presses on different controllers can look like a duplicate. If you do not need this check, choose a specific input mode.

## Rebinding and the live F10 editor

- Remap keyboard bindings and options in the launcher, supply a custom `bindings.ini`, or edit live in the in-game **F10** menu.
- The F10 menu has Picture, HDR & FX, NVIDIA RTX, Untested and Controls pages, and can be driven by keyboard or gamepad.
- Movement and camera options in the launcher: Sprint Mode (Tap A, Hold A, Click LS, Hold LS), Automatic controller layout, prompt style (Auto, PC Keys, Xbox, PlayStation), and vehicle camera auto-center (`F8` cycles Auto 1.5 s / Off / Stock).
- Keep your current controller scheme. With the default keyboard bindings, use **Shift** to run, **Space** to jump or use the handbrake, **Ctrl** to crouch or lean, **N** for the horn, and **Enter** to confirm menus.
- For automatic repeated taps, assign **Shift** to **Auto-Sprint Key** and choose **Tap A** under **Sprint Mode**.
- To mute controller feedback, set **Vibration & Haptics Strength** to **0** in the game's controller settings.

## Partial trigger pressure

For a minigame that needs a steady trigger, hold **U** for LT or **O** for RT. Each starts at 50%. For a single-trigger prompt, a vehicle interaction, or a minigame that does not detect these keys, hold **Alt** as well (the default **RightStickMouse** modifier).

| Hold | Decrease | Increase |
| --- | --- | --- |
| **U** for LT | **7** | **8** |
| **O** for RT | **9** | **0** |

- Use the top row of number keys. Release the number to keep that pressure, then release **U** or **O** to let go of the trigger.
- You can hold both triggers at different levels. For example, to steady engine RPM, hold **Alt + O**, tap **9** or **0** until the gauge is in range, then keep holding **Alt + O**. Existing key assignments take priority.
- In detected two-trigger minigames, the mouse buttons also raise pressure gradually while held and lower it on release.

## Aircraft controls

With keyboard driving enabled, pilots use:

| Action | Keys |
| --- | --- |
| Throttle | `W` / `S` |
| Pitch | `Shift` / `Ctrl` |
| Yaw | `Q` / `E` |
| Landing gear | `G` |

Throttle follows the forward and back bindings. Choose two non-conflicting pitch keys under **Vehicles & Aircraft** to keep those keys on throttle. If either direction has no usable key, forward and back control pitch instead.

## Controllers and PlayStation input

- **PlayStation input mode:** **Auto**, **Native** or **SDL** under **Settings -> Controller -> PlayStation input**.
  - **Native** gives the controller priority and pauses other controllers while it reports input.
  - **Auto** respects your existing environment overrides.
  - Switching input modes keeps your saved trigger and vibration preferences.
- If a PlayStation controller does not respond, install **SDL3** under **Runtimes** and choose **SDL** under **Settings -> Controller -> PlayStation input**, then restart the game.
- **Adaptive triggers:** Strong, Medium, Weak or Off.
- **Light bar:** Dynamic, Off, Blue, Red, Amber, Magenta or White.
- **USB haptics** are supported. Vibration strength is set in the game's controller settings.
- **Stick response:** separate left and right stick sensitivity and Linear/Quadratic response curves, applied live.
- If the mouse pointer stays visible while you use a controller, set `LARP_HIDE_PAD_CURSOR=1`.

## Live hotkeys

| Key | Action |
| --- | --- |
| `F5` | Force on-foot toggle |
| `F6` | Cursor lock / unlock |
| `F7` | First-person view |
| `F8` | Cycle vehicle camera auto-center (Auto 1.5 s / Off / Stock) |
| `[` / `]` | Live aim sensitivity down / up |
| `F9` | Performance overlay |
| `F10` | Settings and live Controls menu |
| `F11` | Dismiss perf alerts or hide the Always bar |
| `Alt+Enter` | Borderless / windowed toggle |

## First-person camera

First-person FOV requires a supported game executable.

1. Open **Settings -> Effects & Camera -> First-person FOV**, or use **F10 -> HDR & FX** in the game.
2. Select **Default** to keep the original camera, or choose 70° to 120°.
3. The number is the base horizontal angle on a 16:9 screen. Zoom and camera effects can change the visible angle.
4. **F7** switches camera mode on supported builds.

## Post-processing and screen effects

In **Settings -> Effects & Camera** (also in `settings.ini` and the in-game `F10` menu), you can toggle:

| Effect | Setting / variable | Notes |
| --- | --- | --- |
| Motion Blur | `motion_blur` | Camera and object motion blur. Motion blur limit and scale are under Advanced tuning. |
| Depth of Field | `depth_of_field` / `LARP_DEPTH_OF_FIELD=0` | Experimental; disables depth-of-field blur so everything stays in focus. |
| Vignette | `vignette` / `LARP_VIGNETTE=0` | Experimental; disables final-pass corner darkening. Re-translates only the composite shaders on next launch. |
| Aim & Speed Vignette | `aim_vignette` / `LARP_AIM_VIGNETTE=0` | Experimental; disables the extra dark vignette and exposure shift while aiming or driving fast. |
| Dark Screen Edges | `dark_edges` / `LARP_DARK_EDGES=0` | Experimental, partial; disables the dark top, bottom and side screen gradients in both the composite and local-exposure grid. |
| Heat Haze | `heat_haze` / `LARP_HEAT_HAZE=0` | Experimental; removes heat shimmer distortion while keeping sky and atmospheric scattering intact. |

The five shader and hook toggles (Depth of Field, Vignette, Aim & Speed Vignette, Dark Screen Edges and Heat Haze) default to **On**. When on, they leave the game's look and the full shader cache untouched.

## Weather and rain fixes

Experimental **Dynamic Weather Fix** and **Rain Fix** options are in **Settings -> Game & Launcher**. Rain Fix also has an Auto, On or Off override saved by F10; Auto follows the launcher toggle. Missions and cutscenes keep their own weather.

## Photo mode export

Use the game's capture action in photo mode to save a full-size SDR PNG.

- The file goes to the `screenshots` folder under KOELSCH's active data directory.
- Run `koelsch.exe config` to see the directory, or set `LARP_DATA_DIR` to choose it.
- HDR10 captures are converted to SDR for the PNG.

## Ultrawide

Ultrawide is enabled in **Settings -> Display** or with `LARP_ULTRAWIDE=1`. See [Graphics and Performance](Graphics-and-Performance#display-hdr-overlay-and-ultrawide) for options, the `ultrawide\uw-options.ini` file and the 3440×1440 and 16:10 presets.

## Next steps

- [Graphics and Performance](Graphics-and-Performance)
- [Configuration and Environment](Configuration-and-Environment)
- [Troubleshooting](Troubleshooting)
