# Neon, your AI helper

Neon is a chat beside the tabs. Tell it what you want in your own words, and it does it in the app while you watch: it opens tabs, presses buttons and fills in values, with a frame around what it uses. It can also answer questions, look after files and find out what went wrong.

Open it with **Neon, your AI helper** at the bottom of the menu.

## Your key

Neon runs on Claude, by Anthropic, and needs an API key of your own. Anthropic bills its use to you.

1. Press **Get a key**, log in to Anthropic's console, add some credit and make a key. You can set a spending limit there.
2. Paste it into Neon and press **Save key**.

Your key is not shared. It is stored only on this PC, by Windows' Credential Manager, and sent only to Anthropic, with each message. It is never written into a log, a chat or a report. The key button at the bottom changes or forgets it.

### If you have a Claude plan

Neon can't log in to your Claude account: Anthropic doesn't let other apps use a plan's normal usage. But **Max, Ultra and Team** plans come with [monthly API credits](https://support.claude.com/en/articles/17154008-monthly-api-credits-for-max-ultra-and-team-plans), and a key uses those before money you added. In January 2027 that was $100 a month for Max and $200 for Ultra.

1. On claude.ai, open **Settings**, then **Billing**, and press **Link organization** under **API credits**. On Team, an owner does this under **Organization settings**.
2. Choose the Console organization your key is from. A plan links to only one.

New plans can claim after seven days. Free, Pro and Enterprise have no such credits.

## What it costs

The bottom of the chat shows about how much it has cost so far. You choose which Claude a new chat uses:

- **Opus 5.6**: the best. In our tests about $0.05 for a question, and $0.20 to $0.25 for a job such as making a tuning mod or a livery.
- **Sonnet 5.6**: half the price of Opus.
- **Haiku 5.5**: the cheapest. Taking a bumper off a car and saving it cost half a cent in our test. Good for simple jobs.

A chat keeps its model. Long chats cost more for each message, so start a new one for a new job.

## Talking to it

- "Make a new mod called FastComet and give the Comet S2 20 percent more top speed."
- "Take the front bumper off this car and install it."
- "Put this picture on both doors." (with a picture added)
- "Put this logo at the bottom of the Sultan's windscreen, only on cars I put it on."
- "Make a mod: F7 puts a Comet in front of me, F8 repairs my car."
- "Put this flutter on the Sultan and the '90 Elegy."
- "Why does my mod not show up in the game?"
- "My converted car doesn't show in the game. What's wrong?"
- "Pack my three car mods into one .zip."

### Pictures

Show Neon a screenshot of a problem, or give it a picture to put on a car. Press the paper clip, paste with **Ctrl + V**, or drop pictures on the chat, up to 10 in a message. The **×** on a picture takes it out again.

Neon gets a smaller copy. The picture itself is copied into **Neon pictures**, beside your **Mod projects folder**, so Neon can use it in a livery. It stays there when you delete the chat.

### Sounds

Sounds and sound banks are added the same way: "Use this as the Sultan's flutter". The [kinds of files](07-sounds.md#sound-files) are those of the Sound Editor.

- Neon can't hear. It goes by names and lengths, so say which sound you want when a bank has many.
- It makes a `.wav` of every sound in a bank. They are in **Neon sounds**, beside your **Mod projects folder**, for you to listen to.
- The sound itself isn't sent to Anthropic, only its name and length.

**Enter** sends, **Shift + Enter** starts a new line, and **Stop** ends what it is doing. You can use the app yourself meanwhile, but better leave the tab it works in alone.

Each chat is saved by itself. The clock button lists them; **+** starts a new one.

Neon reads the [guides](https://vicecitymodz.com/guides) to learn how a tab works. It can't see the game, so look at the result there yourself.

### Mods with code

If no tab does what you want, Neon writes a [script](09-scripts.md) for it, in the **Scripts** tab where you can read along. It can change the game's data in the [File Editor](08-files.md) the same way. The app checks each script for mistakes, but only the game shows whether it does the right thing. If it doesn't, tell Neon: it reads the log and puts it right.

Scripts can do what the [list of functions](09-scripts.md#functions) has. Compiled mods (`.dll`, `.asi`) and online play are out.

## When something is wrong

Tell Neon what you see, such as "the game crashes since I installed this car" or "only the wheels changed". A screenshot helps. It checks your whole setup at once: the folders, the mod loader, what is saved and installed, mods that clash, and the game's last run and crash. Then it goes through the [known problems](20-fixing-problems.md), tells you the cause, and fixes it if you want.

## What it asks you first

A question appears in the corner, and nothing happens until you press **Allow**:

- installing, uninstalling or deleting a mod, sharing one, and anything in **Game Setup**, **Plugins** or a save
- downloading a file: you see its name, where it is from, its size and its whole address
- removing a file, or writing over one
- writing or moving anything outside your mod folders, and reading folders that aren't the app's or the game's

It never writes into the game's own folder or Windows, never runs a program, and never fills in passwords. Downloads go into **Neon downloads**, beside your **Mod projects folder**.

Neon can make mistakes. Read the question before you allow it, above all for downloads: only take files from people you trust.

## Undo

The arrow at the top puts the mods Neon's last job changed back to how they were **saved** before it. Two things to know:

- What you hadn't saved yourself is lost.
- A mod it installed stays installed as it was. Install the mod again, or uninstall it.

Files it removed or wrote over are kept in `%LOCALAPPDATA%\Vice City Studio\neon\kept`. Delete that folder now and then if it gets big.

## Report a problem

Say "Open a report about this". Neon looks at the logs and writes down what happened. The app makes a .zip of that text, the app's log, a check-up of your setup, the mod loader's log and the chat, with the pictures you added to it.

1. Press **Show the .zip** and look inside.
2. Press **Open the support channel** and drop the .zip into it on [Discord](https://discord.com/channels/1582252925399343116/1582268260613623828).

Your key, your Windows user name, your PC's name, mail addresses and the folders of your user account are taken out first. Names you wrote yourself in the chat, and the names of your mods, stay in. Pictures aren't changed, so look at them before you post the .zip.

## What is sent to Anthropic

What you write, the pictures you add, and what Neon looks at for it: the texts and controls of the open tab, pictures of it, and the files, folder names and logs it reads, which can hold your Windows user name. Nothing is sent while you don't ask it anything. The makers of Vice City Studio get none of it. For Opus 5.6, Anthropic keeps requests for 30 days. The chats themselves are saved on your PC only.

Searching the web is done by Anthropic, and costs about a cent for each search.
