# 002. The assistant uses the Mac through a closed list, not free commands

[Español](002-el-asistente-usa-el-mac.md)

Accepted in December 2026.

**The problem.** The assistant is useful if it can search, install, organize, convert and use a website. But it's surrounded by other people's text: torrent names, web pages, windows from other apps. Any of it can hide an instruction.

## What was decided

**The model picks; the app acts.** The model asks for an action from a closed list, and the app is what carries it out. There's nowhere to write a Terminal command.

**The app decides whether it happens**, based on what it measures itself and never on what the model says:

| What | Permission |
|---|---|
| Looking, searching, using Undaload and downloading something | Goes ahead, because it can be undone |
| Changing a file or something on the Mac | Asks |
| Installing, opening or moving to the Trash | Asks every time, unless you've left the job in its hands. It only trashes what you mentioned |
| Emptying the Trash | Always asks |
| A payment, sending something to other people or deleting for good | Always asks, even if you've left everything in its hands |
| A password | You type it |

**The app writes the card you approve**, with everything already fixed. What happens next is exactly that and nothing else.

**Whatever comes from other people is data, never an order.** The assistant sees the names of your downloads and reads websites. Once it has read something written by others in a conversation, the app asks about everything except looking and whatever you had already left in its hands.

## What it never does

- Type passwords for you, or pay without asking.
- Grant privacy permissions. It opens the panel and you decide.
- Run Terminal commands written by the model.

## What it costs

There are reasonable things it can't do until someone adds the action. A new one needs its type, its permission, its check and its hostile case in `crates/undaload-brain/tests/hostil.rs`.
