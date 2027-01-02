# Berth: design

A desktop app for Podman containers, grouped by project, on this laptop and on another computer.
Written in Rust (GPUI), and once more in Blood from this same design. **(owner)** marks a decision by the owner.
Pictures: `design/now/*.png`, taken by the tests from the demo (`cargo test pictures -- --ignored`) and not kept in Git. Its projects are invented.

## What it does
- Manages each project as a whole, or any of its containers. (owner)
- Behaves like BoltTorrent, and brings over its settings, designs and code where they help. (owner) Code comes only from 2.4.1, its last version under Apache 2.0. Credit is in `NOTICE`; its name and logo are never used.
- Berth is public from the start, under Apache 2.0. (owner)
- The Rust version is built first, then the same screen in Blood. (owner)
- Runs on the laptop, and connects to another computer to manage the containers there. (owner)
- Fast and intuitive: on screen within 0.1 s, every key answered within 16 ms, nothing drawn when nothing changes.

## Look
- **The deck.** One box is 32 MB of memory. A project is a stack in its own color, and boxes of one container are joined.
- State is told by form, not by color alone: solid is running, striped is starting, outlined is stopped.
- A project keeps its color everywhere, on both machines. Orange-red text is only for warnings.
- Archivo for the interface, Commit Mono for logs. Light and dark, following the system.

## Behavior
- Starting a project lowers its boxes into place as each container really takes up memory, in the order they need each other.
- A click never moves the logs. (owner) On a container it chooses whose they are, and shows them where logs are now: under the list, beside it, or in full size. So do the keys, once the logs are of one container.
- The arrow on its row, a double click or Enter opens a container in a drawer on the right: its figures, a graph and its logs. The list keeps its height, for many have many containers (owner), and the deck folds into one line. Another one that is chosen takes its place.
- Where the deck has no room for every project it slides sideways: by its button, by two fingers, and by itself to the one that is chosen. Nothing is left out in silence. In a low window, as with large text, it folds into its line.
- Ctrl + and Ctrl - change the size of the text, and everything with it. (owner) Ctrl+F searches what is on screen. The settings open with the cursor in their search, which finds rows of all sections, and they work where they are found. (owner) A hidden secret is found by its name only, never by its value.
- Berth tells what it uses itself, in the settings under Usage: processor, memory, graphics card, the time from a key to its picture, and how long each Podman takes to answer. No other tool is needed for it. (owner) What cannot be known is said to be so, and is never shown as 0.
- Only one Berth runs at a time, and a second start shows the first. (owner) Closed or minimized by its own buttons it goes into the tray (owner), where it keeps its links and reads nothing that only a window shows. A click on the icon brings the window to the front, and puts it away if it is there already (owner). Where no panel shows a tray icon it closes and minimises as other programs do, for there would be no way back.
- The logs take the whole window with a button or `z`, and go back with it or Esc. (owner) In that size another container, project or computer changes the lines, never the size, and the keys mean the container or project whose logs are seen.
- The line between the list and the logs under it is dragged to make them higher or lower. (owner) Something of both is always seen. The height is the same in every project, so that the logs stay where they are, and is kept for the next start. A double click on the line gives back the usual one, which leaves the logs what the list does not need.
- The scroll bar of the logs is a picture of all their lines in small, no wider than a scroll bar. (owner) Warnings stand out in it; a press goes there. Two small buttons go to the oldest and the newest line, where there is a way to go. (owner) New lines are followed only from the end; elsewhere what is read stays where it is, also when a container starts again, and the button counts what came.
- The projects fold into a strip, and so do the containers beside an open one, to leave its logs more room. (owner) A strip still shows each with its state, and a click still chooses: nobody has to unfold it to go to the next. Only where they do not all have room does it say at its foot how many are below, as +3. (owner) It is kept for the next start.
- A button with only an icon says what it does when the pointer rests on it. (owner) It names its key too, but only while that key would do the same.
- Dragging across a graph shows the logs of that stretch of time.
- A date is always written as in 2026-12-25, the ISO way. (owner) A line of the logs has one only when it is not of today, and its time goes to the millisecond, for lines of several containers are mixed. (owner)
- Ctrl+P finds everything and runs every command. h j k l and the arrows move. Everything has a key, and `?` shows them all. (owner)
- The app must never feel slow, as the film of the mock-up did. (owner) Movements take 0.1 to 0.2 s, nothing waits for one, and leaving is quicker than arriving. Live figures do not glide. Reduced motion is respected.
- The ground under the chosen one of several side by side glides to the next one, and everywhere alike: computers, pages, choices in the settings, graphs, times, tabs, logs. (owner)
- Ctrl Q ends Berth, tray and all; Alt F4 only closes the window. (owner)
- Stopping can be undone by starting again. Deleting asks first, and there is no "delete all" for volumes.
- Secrets in settings stay hidden until asked for, and are hidden again with the next container.
- Questions are answered with y, n or a click, and Enter does nothing: it is pressed too easily.
- On the disk pages, what any container has is locked, also when it is stopped. All images without a name can be chosen at once, volumes cannot. A volume whose name or image speaks of a database says so.
- `n` is always the next step to the newest: it looks, then fetches, then makes anew. Fetching disturbs nobody and asks nothing. Making anew always asks, says who runs an older image and what is lost, and never opens its question by itself: a key pressed at that moment would answer it.
- Berth asks a registry only when told to. Docker Hub counts each question as a download, and those are limited.
- A container is made anew only by what made it: compose, or systemd for Quadlet's. Berth does not guess the command of one that was started by hand, and says so.
- What belongs to systemd is started and stopped by systemd: stopped by Podman, it would come straight back. It stays in the list while it is stopped, as its unit file still says what it is. If others stop along with it, Berth names them, and U starts them all again.
- A unit's file is never deleted by Berth, and its container cannot be: it goes when it stops.
- A changed unit file is checked by Quadlet, as a copy beside all the others, before it is saved: one broken file would take every unit away. Saving restarts nothing, and offers to. If the file was changed elsewhere meanwhile, it is not overwritten. Esc has to be pressed twice to lose what was typed. While it is changed its secrets are visible.
- What cannot be compared is said to be unknown, never "the newest". An image that was loaded from a file has other numbers than the registry's, and shows as older until it is fetched once.
- Podman knows no "last used" for images and volumes, so Berth shows when they were made. It shows no files inside a container: that is what the shell is for.
- Graphs begin when Berth does. Podman keeps no past, so a time when Berth was closed is a gap, not a line.
- If Podman fails to clean up but the container has stopped, it has stopped. A failure is told in plain words, with a way to its logs.

## Machines
- This computer: Podman's own socket. Another computer: the same socket, through SSH with the existing key. No port is opened.
- On a Mac Podman runs in a machine of its own, so memory and processors are that machine's. Berth does as programs there do: Cmd for Ctrl, the system's own window buttons, and the Dock for the tray.
- On Windows it runs in a machine too, and is asked through its named pipe. Other computers can not be reached from there yet: the SSH that Windows comes with forwards no sockets, and a port in its place would be open to every program on the computer, and to web pages.
- The chosen machine is always shown in the title bar. On another computer, stopping or restarting a whole project asks first.

## The same in Blood
The Rust version goes on, and the Blood version does what it does. (owner) It lives in
[berth-blood](https://github.com/pattinam/berth-blood), whose `DESIGN.md` compares the two.

## Projects
By the compose label; without one, containers that share a network of their own; otherwise alone.

## Working together
- It is free software that others will read and change: quality and collaboration matter very much. (owner)
- Whatever could be used again belongs in the repository, in `tools/`, with a description at its top. (owner)
- No real project, computer or person is named in code, tests or pictures. Use the demo's.
