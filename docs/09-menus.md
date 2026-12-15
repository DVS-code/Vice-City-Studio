# Menu Editor

Changes the game's menus and HUD on a picture of the screen: words, pictures, colours, places and sizes.

## Working with it

- Pick a menu on the left. Its elements are listed there as well.
- Click something on the screen to select it. Drag it to move it, drag a corner to resize it. A picture keeps its proportions unless you hold Shift.
- Arrow keys move it a little, with Shift more. Delete removes it. Escape selects the group it is in.
- Ctrl + drag moves the selected element even when another lies over it. Shift keeps the direction while moving.
- The wheel with Ctrl zooms. Drag with the right button to move the view.
- A menu with several screens has a list at the top left to switch between them.
- **Show hidden** draws what the game shows only at times.

## Changing things

- **Words**: type new ones. They change everywhere the game uses the same text.
- **Replace picture**: any picture file. It changes everywhere the game uses the same texture.
- **Texture**: shows another texture of the game instead, only here.
- **Colour**: pick another colour of the game's palette for this element, or change the palette's colour in the whole game.
- **Add** puts new words, a picture or a box on the screen.

## What a button does

Select a button. **When pressed** on the right says what it does in the game, and can be changed:

- **Open a screen of the game** or **a page of this menu**, as the game's own buttons do.
- **Open a website** in your browser.
- **Run a Lua script**, which can do things in the game: spawn a car, change the weather, go to a place. **Scripts…** opens the [Scripts](09-scripts.md) page to write one.
- **Start a program** on your PC.

**Close the menu afterwards** goes back to the game, so you see what the script did. A website or program opens over the game, which can minimise a game in full screen.

These need the mod loader of this version. It is put in place when you install the mod.

The changes go into the mod named at the bottom right; [more about it](08-files.md).

## What to know

- A picture is drawn at the size of its place in the menu, not at the size of your file. If yours has another shape than the old one, resize it here until it looks right.
- Grey, slanted words are filled in by the game while it runs, such as money or a name. Their place, size and colour can be changed.
- The fonts here only look like the game's, so the width of words can differ a little.
- Elements in a row or a grid make room for each other. Moving one may move its neighbours.
- **Edit XML** opens the same menu in the [File Editor](08-files.md), for what can't be done on the picture.
