# HallJoy 1.7.3 for Windows x64

Use one key for two actions at different depths, or turn on **Rapid Trigger** to repeat a gamepad button with a small movement. You can also preview a keyboard layout before selecting it.

**Updating from 1.7.2?** Close HallJoy, replace **HallJoy.exe** and reopen it. Your profiles carry over. Rapid Trigger is off by default.

## Gamepad buttons

- **Button ranges (DKS).** On the Keyboard tab, drag the blue handle to set the press point and the red handle to set the upper limit. Click either percentage to type an exact value. Leave red at 100% to keep the button pressed at full travel.
- **Two actions on one key.** Bind A and B to the same key and give them separate ranges. Try A at 10–60% and B at 60–100%. As you press deeper, A hands off to B. On the way back up, A activates again when you cross below 60%.
- **Rapid Trigger.** The same handles now set how far you move down to press and up to release. Set both distances to 10% to try it. A release distance of zero responds to even the slightest upward movement.
- **Override** now controls the selected key’s curve and button settings together. With Override off, changes apply globally. The graph follows the selected key and shows the next switching point.
- On the **Keychron K4 HE**, Rapid Trigger and custom button ranges use HallJoy’s software mode. The current onboard firmware cannot store these settings.
- **Block Bound Keys** keeps working while HallJoy has focus. Blocked keys still show analog travel without a green digital dot. Text fields and shortcut capture continue to accept input.

## Remap and navigation

- Hold **Ctrl** while adding a stick direction or trigger to share its travel across keys. A chain marks each member. Hover one to highlight the group and see each key’s share.
- Binding icons now move and resize smoothly when you pick up, add, swap, remove or return a binding. Gamepad controls wrap into four rows in narrow windows. MIDI notes stay inside their panel.
- Tabs switch on press. Hold the left mouse button and drag across tabs to slide between pages. Release to snap to the nearest tab.
- The response graph keeps its fine grid lines visible. Slider handles highlight as you adjust them. Profiles show the icon of the first assigned game.

## Layouts and Input Overlay

- Search by brand or model. Hover a model or variant to preview the keyboard before making a selection.
- In **Input Overlay**, choose WASD, arrows, WASD with Space, WASD with Shift, Ctrl and Space, QWER + DF or DFJK directly. Choose **Use another keyboard** to browse the full keyboard list.
- Custom layouts appear beside the game presets. Rename them or confirm deletion in the same scrollable menu. Existing keyboard overrides stay with their manufacturer.
- Corrected the shape and clickable area of two-row Enter keys on several ISO, JIS and ABNT2 layouts. Existing user edits are preserved.
- Improved Windows icon scaling, spacing around Automatic layout and text clipping in compact captions.
