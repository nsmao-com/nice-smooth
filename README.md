<p align="center"><img src="docs/images/banner.webp" width="100%" alt="The bar over three wallpapers: its glass takes their colours while the pill shows music, a message and the volume"></p>
<h1 align="center">Nice Smooth</h1>
<p align="center">A fork of <a href="https://github.com/fursonek/smooth">Smooth</a> with its own releases and updates.</p>
<p align="center">A shell for Windows 11: a floating bar of glass islands, and one pill that grows into whatever you need.</p>
<p align="center"><a href="https://github.com/nsmao-com/nice-smooth/releases/latest">Download</a> · <a href="https://discord.gg/ypYdthMUR6">Discord</a> · <a href="CHANGELOG.md">What is new</a></p>

![Dark theme: quick settings, home panel and Start above the bar](docs/images/dark.jpg)

Smooth takes the place of the taskbar, the Start menu, Alt+Tab and the quick settings. It is one native program
written in Rust, drawn by the compositor that Windows itself uses. No browser engine, no background service, no account.

> **State: 0.6, early.** It runs, and it is careful with your taskbar, but it is young, so expect
> rough edges. `smooth --try` starts it next to the normal taskbar and changes nothing.

<p align="center"><a href="https://discord.gg/ypYdthMUR6"><img src="docs/images/discord.webp" width="100%" alt="Join us on Discord: get help, show your desktop, talk to the people who build it"></a></p>

## What it does

**The bar** has one island per thing: apps, date and weather, memory, processor, graphics card, disks, network, AI plan
limits, GitHub activity, screen time, wallpaper. Drag islands and apps to reorder them, within the middle of the bar or to one of its
ends, or put them all on one strip of glass from side to side. Icons grow under the pointer, windows show live previews
that can be dragged to where the window should go, a program that wants you turns amber. It appears on every screen, at
the bottom or at the top. It can hide by itself, always or only while a window reaches it: touch the edge of the screen
and it comes out from under the pointer, spreading to both sides.

In *Settings → Bar → Layout*, choose *When maximised* or *Always* under *Background behind the bar*.
*Original* joins the islands into one strip. To keep them separate, choose *Match* to extend broad areas of
window colour, *Fade* to blend one colour into the wallpaper, *Dock* to add a rounded tray, or *Frost* for
blurred wallpaper. Match, Fade and Dock sample nine rows of pixels next to the bar after windows settle.
No images are saved. Screens with private previews use the theme colour instead. Split bars keep their own layout.

Under *Settings → Apps*, adjust *App icon spacing* (38–62 px, normally 42) without resizing icons or the bar.
Set *Hover background* to 0% to remove the highlight behind Start and apps, or lower it to soften the effect without changing magnification.
Turn on *Separate pinned and running apps* to keep pins first, with a divider before the other open apps.
Drag within either group to reorder it. Opening a pinned app does not add it to the second group.
If the row fills up, open *More apps* to reach the rest.

For live thumbnails, turn off *Show window titles* to read titles only on hover, or turn on
*Compact preview spacing* for a larger picture with less padding. Neither option changes the title list.

Under *Settings → Islands*, turn on *Reserve room for the pill* to keep its neighbours steady when music starts.
Smooth uses spare space only, up to a 340 px slot. A wider notification can still move its neighbours.
To widen the visible pill itself, set *Minimum pill width* to 220 or 340 px. The pill gives space back to apps
on a crowded bar. A dot or folded album cover keeps its usual size.
Enable *Task View* in the same section to open Windows Task View with a click. Right-click for the desktop menu.
When Start or Search replaces the pill, the search box shows volume and brightness changes.
Turn on *Small changes* to see Scroll Lock and Insert alongside Caps Lock and Num Lock.
Insert shows the Windows toggle state; individual editors may handle overtyping differently.

Right-click the bar and choose *Processes* to compare memory and CPU use by program.
Choose *Open apps* to filter out background programs, or click a column heading to sort.
Pause the readings to keep rows still while you inspect them. Select a program to open its
folder or, where allowed, confirm *End task*. The speedometer opens Task Manager.

Open *Processor* to see how many processes, threads and handles Windows is tracking.
Open *Memory* to compare physical memory in use with the amount Windows has committed
and its commit limit. Smooth requests these extra counters only while a panel needs them.

On a taskbar button, *End task* is offered only when Smooth can identify one process.
Use *Close* or *Close all windows* to give the app a chance to save your work.

Choose *Islands → On the disk island → Speed* for read (R) and write (W) rates in bytes per second.
Open the disk panel to compare drives. A dash means there is no reading yet, not zero traffic.
*All together* adds the available readings. Mapped drives are marked *Network*; Windows may not
provide speed counters for them. Smooth checks their free space in the background only when
the panel is open or their space is shown on the bar.

Choose *Temperature* to show the hottest local disk, or select one physical drive without
changing your free-space or speed selection. Partitions share a reading. Point at a disk in the
panel to see any additional sensors. A dash on the bar means Windows has no reading for that drive.

Open *Network* to compare live transfers with the adapter's negotiated *Link speed*.
Switch between MB/s and Mbps in the panel to change the units there and on the bar.
Under *Islands → Network*, turn on *Track data usage* to count downloads and uploads.
Point at a day in *Last 7 days* to see each direction separately.
Reset the *Session* row to measure a single transfer without clearing today’s, this week’s or
this month’s totals. The session counter starts over when Smooth restarts.

Under *Appearance*, *Cycle accent colour* changes the accent every minute. Turn it off to return to your previous colour.
*Colour from the album cover* tints the music pill independently of that choice.

Hover over a player on the bar to play, pause or skip tracks from its window preview. Smooth shows the controls the
player offers to Windows when it can match the app to a single media session. Turn off *Settings → Home panel → Music*
to hide these controls.

Choose *Pin player* on the music card to prefer that app while it plays. The dots still switch sessions temporarily.
Smooth remembers the app ID, not the song or browser tab. Unpin on the card or in the pill settings.
Click an empty area of the standalone player to collapse it. For Apple Music on Windows,
lyrics highlight one second early to compensate for coarse position updates. Clicking a line
still seeks to its original timestamp.
The pill centers the current lyric, showing title and artist instead during gaps. Quoted soundtrack
credits are dropped for lookup. In Chinese, Windows converts lyrics locally to the interface script;
tracks with kana or Hangul are left alone. Character mapping can miss context-dependent spellings.
To keep the song, lyrics and playback controls without the audio animation, turn off
*Settings → Islands → Music waveform*. Smooth stops listening for levels when no waveform is visible.
Long titles stop scrolling when playback pauses.
In the full music pill, enable *Always show* under *Keys for the music* to keep playback buttons
beside the title or lyric. Hovering then leaves the text and waveform in place.

**It answers to the touch.** Icons give way when pressed and hop when they open something, until its window is there. Buttons
light up from the point of the click, islands rise to meet the pointer. There is a calm style without the bounces, and
three speeds.

**The pill** in the middle shows what matters now: the music with a live sound wave, a running timer, the next event, a
notification, a volume change, a microphone or camera in use, a login code to copy. Click it and it becomes the home panel:

- player with seeking, a volume of its own and, if you switch them on, the words of the song; timer, stopwatch and focus mode;
- stash: the last things you copied, and files you dropped on the pill, ready to be dragged out again into any program;
- to-do list, notifications, calendar. “Dentist at 3 pm tomorrow” is enough to add an event. The pill can remind you a few
  minutes before one, and when it is a video call, a click joins it.

Use the arrow beside a to-do to read, copy or edit the full text without ticking it off.
Press **Enter** to save an edit or **Esc** to cancel it. Editing keeps the original date and completion status.
To schedule from now, type **半小时后开会** in the to-do or calendar field, even on another day's page.
**下周五下午三点复盘** means 3 pm on Friday of the following week. For a countdown instead,
type **倒计时二十五分钟** in Start or **二十五分钟** in the timer field.

**What you copied** opens with <kbd>Win</kbd>+<kbd>V</kbd>: texts, links, colours, files, and pictures you can actually see.
Type to search, arrows to choose, and <kbd>Enter</kbd> puts it right where you were typing. What you use often can be kept for good.
Press **Ctrl+1** through **Ctrl+9** to paste from the first nine results in list order, including pinned entries.
For example, type part of a file name and press **Ctrl+2** to paste the second match.
The text in a picture can be copied, and a link becomes a QR code for your phone. How many things stay, and for how long, is up to you.
Smooth skips history capture when Adobe Illustrator owns the clipboard so that it can finish copying and pasting its objects.
Turn on *Show “Copied” in the pill* under *Privacy* for a brief confirmation without showing the copied content.
Click the confirmation to open clipboard history.

Choose **Read QR code** on a screenshot or right-click a picture in <kbd>Win</kbd>+<kbd>V</kbd> to read it on this PC.
Check the result before choosing **Copy** or **Open link**. Press <kbd>Esc</kbd> to go back to the picture.
Authenticator setup codes stay hidden.

**A screenshot** flies into the pill and waits there for a few seconds. Drag it straight into a chat or a folder, or point at it for a
closer look and draw on it. If you do nothing, it goes away by itself, and is in the list if you need it later.
A finished download can wait there in the same way, if you switch that on under *Settings → Notifications*.

![The clipboard list and a screenshot in the pill](docs/images/clipboard.jpg)

**Start and search** open with the Windows key: apps, Steam games, programs on your desktop, settings, the tools of Windows such as
the Device Manager, files, sums (`today + 90` too), a few words with a meaning of their own (`timer 10`, `yt lo-fi`, `gh rust`), and the web. A right click on an app pins it, runs it as administrator, shows where
its file is, or uninstalls it. One slip of the fingers does no harm, nor does Russian typed on the English layout or the other way round.
For app names, `кило` also finds Kilo and `kilo` finds Кило. Names matching what you typed come first.
Type at least two characters of an app name, its Start alias or a window title to find open windows.
For example, search for `notepad` to switch to a document even if its title only shows the file name.
Scroll through all matches or use ↑/↓ and Page Up/Page Down. Choosing an app even far down the list teaches Start which
one you meant by those letters. The weight of a choice halves every two weeks. After choosing
Command Prompt for `cmd`, typing just `c` can find it even when Windows calls it 命令提示符.
If Smooth itself runs as administrator, normal launches go through the desktop's Explorer
instead of inheriting Smooth's privileges. Choose **Run as administrator** explicitly when you need it.
Pinned apps can be dragged into order, and onto one another to make a folder.

For a longer list without a wider menu, go to *Start and search → Start → Panel height*.
Choose 40–100% of the available height or **Automatic** to fit the contents. Smooth leaves
room for the search controls. Page Up and Page Down move by the number of full results in view.

To create a desktop shortcut, drag an app from **All apps** or a Start search result onto the desktop.
Windows places the shortcut and keeps the original in Start. Press **Esc** to cancel. Steam games listed
only by their library address need a shortcut from Steam first.

Below the pins are all apps, as tiles or as a list with letters. Choose **Recent** beside **All apps** in the grid to put
the programs you just used first. Smooth keeps the order of up to 256 app IDs locally, without window titles or timestamps.
Turn on **Recently used apps** in **Start and search** for a separate row above recent files, even without the grid.
It skips open apps, visible pins and hidden apps. Until the first recorded visit, it uses existing screen-time totals.
Choosing **By name** keeps only the latest 40 IDs if the row is on; turning both features off clears the order.
Private screens omit the row and always show the grid by name.
Start opens out of the pill, at its button or in the middle of the screen, and the web is
searched with the engine you like, or with an address of your own.

Type `%TEMP%`, `%APPDATA%` or `~/Downloads` in Start to open a folder directly, even if
indexed search is off. Select a file or folder and press **Ctrl+Shift+C** to copy its path.
For an executable on a drive, **Ctrl+Enter** requests administrator access; Enter opens it normally.
Game shortcuts from Epic, GOG, Ubisoft, Battle.net and EA can also appear in Start when
Windows leaves their `.url` files out of All apps.

Enable **Win+R** in keyboard shortcuts to use Smooth Run. Press **Ctrl+Shift+Enter** to
request administrator access. To forget just one command, type its first few letters,
use **↓** to recall it and press **Shift+Delete**. Your original text comes back.
The history is local to this session and hidden on private displays.

If you use Everything, enable it under *Settings → Start and search → Find files*. Try `ext:pdf report` or
`*.png | *.jpg`. Choose **Everything results** to sort files by name or path (A–Z), size (largest first),
run count (most first), or a date (newest first). Smooth asks the Windows index instead if Everything is unavailable.

**Alt+Tab** shows live windows. Type to filter, press a number to jump, Delete or Ctrl+W to close.
For Chinese names, try `wx` or `weixin` for 微信. **Home** and **End** go to the first and last matches.
If a window won't come forward, try *Apps and windows → Switch windows → Let Windows activate the selected window*.
You still choose from Smooth's previews.
Click a gap between windows or press Esc to cancel without switching. For a close button on each tile,
turn on **Close buttons in Alt+Tab** in Settings.

**On a touch screen** a tap is a click, a finger that rests opens the menu, and lists scroll with it and go on when they are pushed.
Tapping a text field calls the keyboard of Windows, and the bar and its panels move above it.

**AI plan limits** of all your accounts are one small mark on the bar, a ring for each that empties as the plan is used,
quiet until little is left. A click shows how much of every limit is left, when it starts over, and whether it will last at
this pace. The numbers come from what other programs keep on your computer: [T3 Code](https://github.com/pingdotgg/t3code)
(every account you use in it, also when it works in WSL), the Claude app, Claude Code, Codex, Gemini via Antigravity Tools, or [any file or address of your own](#limits-from-anywhere).

**Agents.** If you let several of them work in T3 Code, the pill can tell you when one is done, has a question or needs your
permission, and a click opens that thread. Off until you switch it on under *Notifications*.
For Claude Code, Codex or your own tools, [local AI sessions](#local-ai-sessions) can use the top island independently.

**Quick settings** hold Wi-Fi, Bluetooth with the batteries of your devices, sound output, a volume for every app, brightness
(external monitors too), power mode, colour picker, night light, and the icons other programs keep in the notification area.
The tiles can be chosen and put in order under *Settings → Quick settings*, where more of them wait: dark mode, airplane mode,
hotspot, VPN, battery saver, muting the microphones, and what a second screen shows, as with <kbd>Win</kbd>+<kbd>P</kbd>.
While a USB stick, a card or an external disk is plugged in, it has a line there to open or eject it.

**The language of the keyboard** stands next to them as soon as you have more than one: a click opens the list, the wheel
goes to the next. Input methods sharing a layout appear under their Windows names. The check mark follows the active method
while the bar still shows the typing mode. Selecting a text service switches it for the current desktop, not the saved default.
The clock can have seconds and other dates, the batteries of your Bluetooth devices can be small rings, and what
you do not need can be hidden, all under *Settings → Islands*.

![Light theme: weather, home panel and Start](docs/images/light.jpg)

Colours follow the wallpaper. There is a dark and a light theme, keyboard control everywhere, names and values for screen readers,
and no movement when Windows is told to show no animations, or when you switch them off in Smooth alone.
While Windows saves energy, Smooth does too: calmer, with glass made from the wallpaper and nothing that keeps moving.
If you use a contrast theme in Windows, Smooth takes on its colours, with plain backgrounds instead of glass and outlines around cards,
buttons and fields.

Press **Ctrl+F** in Settings, Start, the font menu or clipboard history to select the current search.
In Settings, try `rwl 阴影` to find the taskbar shadow in Chinese. Press **↓** or **Enter** to focus
the first matching group and **Enter** to open it. In the font menu, try `wryh` for 微软雅黑.
Use **Page Up** and **Page Down** in long menus. On a Settings slider, use **←** and **→**
to adjust it or **Home** and **End** to go to its limits.

**Languages:** English, Čeština, Deutsch, Español, Français, Italiano, Magyar, Polski, Português, Tiếng Việt, Türkçe, Русский, 日本語,
简体中文, 繁體中文 and 한국어. Smooth follows the display language of Windows, or the one you choose under *Settings → General*. A better word
or another language is [a small change](CONTRIBUTING.md#languages).

| Keys | |
|---|---|
| <kbd>Win</kbd> or <kbd>Ctrl</kbd>+<kbd>Esc</kbd> | Start and search; <kbd>→</kbd> at the end of what you typed reaches the buttons of the chosen result |
| <kbd>Win</kbd>+<kbd>1</kbd>…<kbd>9</kbd> | that app on the bar; with <kbd>Shift</kbd> a new window |
| <kbd>Win</kbd>+<kbd>Ctrl</kbd>+<kbd>Shift</kbd>+<kbd>1</kbd>…<kbd>9</kbd> | request administrator access for that app. You can also Ctrl+Shift+click an app on the bar, in Start or in search. Windows still asks for permission. |
| <kbd>Win</kbd>+<kbd>Alt</kbd>+<kbd>1</kbd>…<kbd>9</kbd> | the menu of that app on the main screen, including its jump list when enabled |
| <kbd>Win</kbd>+<kbd>A</kbd> | quick settings |
| <kbd>Win</kbd>+<kbd>X</kbd>, or a right click on Start | the tools of Windows, a terminal, and shutting down |
| <kbd>Win</kbd>+<kbd>X</kbd>, then <kbd>U</kbd> | open the power menu. Release the keys, then press <kbd>U</kbd> to shut down, <kbd>R</kbd> to restart, <kbd>S</kbd> to sleep, <kbd>H</kbd> to hibernate if available, or <kbd>I</kbd> to sign out |
| <kbd>Win</kbd>+<kbd>N</kbd> | notifications in the home panel |
| <kbd>Win</kbd>+<kbd>Ctrl</kbd>+<kbd>V</kbd> | volume of each app, and where the sound goes |
| <kbd>Win</kbd>+<kbd>B</kbd> | focus the first notification-area icon in quick settings, or behind the arrow of the tray icons. Use the arrows to choose one and <kbd>Shift</kbd>+<kbd>F10</kbd> or the Menu key to open its menu |
| <kbd>Win</kbd>+<kbd>V</kbd> | what you copied; <kbd>Ctrl</kbd>+<kbd>Enter</kbd> copies it without pasting, <kbd>Ctrl</kbd>+<kbd>P</kbd> keeps it, <kbd>Ctrl</kbd>+<kbd>Tab</kbd> shows only pictures, texts or files |
| <kbd>Alt</kbd>+<kbd>Tab</kbd> | windows |
| wheel over the pill or the status | volume. *Settings → Bar → Mouse wheel over the bar* makes it switch virtual desktops instead, over every island |
| middle click on an app | new window by default. Turn on *Settings → Apps and windows → Middle-click to close an app* to close all its windows instead |
| drag a pinned app in Start | put it where you like; dropped on another app it makes a folder. <kbd>Ctrl</kbd> with an arrow does the same without a mouse |
| <kbd>Shift</kbd>+click on an app | new window |
| wheel over an app | goes through its windows or changes its volume, once *Settings → Apps and windows → Scrolling over an app* says so |
| click on an app with several windows | the next one. *Settings → Apps and windows → Several windows of an app* can show all of them instead, or give each an icon |
| drag a window's preview | move it to this or another screen. Drop a resizable window at the left or right edge for half the work area; <kbd>Esc</kbd> cancels |
| drop a file on an app | the app opens it. Wait instead, and its window comes forward, or its windows to choose from; over *Show desktop* the desktop does |
| drop a program or a shortcut between the apps | it is pinned there |
| right click | menu; <kbd>Shift</kbd>+right click on a notification-area icon to pin it, unpin it or end its program |
| <kbd>Shift</kbd>+*Restart* | restart into the recovery options of Windows |

Each of these can be handed back to Windows in the settings.

Turn on *Settings → Bar → Floating panels* to open Start, search, quick settings and other panels above the bar without moving its icons.
If the bar is at the top, panels open below it. Turn the switch off to let the islands expand again.

In the clock calendar, select the month heading to see the year. Use the wheel or <kbd>Page Up</kbd> and <kbd>Page Down</kbd> to change years.
Choose a month to return to the agenda on the same day of the month (or its last day). <kbd>Esc</kbd> returns without changing the date.

In **Weather and accounts → Calendars**, turn on **Chinese holidays and make-up workdays** to show 休 (day off)
and 班 (make-up workday). Choose **Subscribe** for the community [ShuYZ calendar](https://github.com/lanceliao/china-holiday-calender)
via cdn.jsdelivr.net, or add a local copy of its .ics file. The switch alone makes no network request.
Select **Refresh** to reload your calendars. A saved copy means the latest download failed and Smooth is showing older data.

To show the bar on the main monitor alone, turn off *Settings → Bar → On every screen*. With a bar on every screen, *Open apps* below it chooses
whether each shows all open apps or only those with a window on that screen. With several monitors, *Settings for* at the top of the pages *Bar*
and *Islands* chooses one of them: whether it has a bar, when that hides, and which islands are left out there.

Turn on *Settings → Islands → Show desktop* for a button in the corner that works like <kbd>Win</kbd>+<kbd>D</kbd>.
Click it to show the desktop and click again to bring your windows back. Drag it along the bar to move it.

Add **Switch windows** under *Settings → Islands* for a live window grid that stays open without holding Alt.
Click a window, or type to filter and press Enter. Escape or a click outside cancels. This works even
when Windows handles Alt+Tab. The separate **Task View** button still opens Windows virtual desktops.

*Settings → Islands → Virtual desktops* shows them as dots or numbers. Click one to go there, or the one you are on for Task View. The wheel
goes to the next, and a right click opens a menu to add or close one.

Right-click an app on the bar to see its jump list with shortcut icons when available. Point at a file to see its full
path, including folders that distinguish two files with the same name. Private screens omit these lists.

To see unread badges only in Smooth, turn on *Show badges on apps* in *Apps and windows* and
turn off *Follow Windows badge settings*. This does not change the Windows taskbar or the separate window counts.

If an open window is missing from the bar and Alt+Tab, look under *Settings → Apps and windows → Always show*. Apps that ask to be left out are listed
there, and so are overlays that let clicks through. Switch one on to see its windows.

To keep a notification-area icon on the bar, open quick settings and drag it there, or choose *Pin icons* beside *In the background*.
You can also use *Settings → Islands → Tray icons*, where icons you never need can be hidden. Pinned icons appear together while their
apps are running. Drag them to change their order or to take one off the bar, and the rim of the group to move it. When space runs out,
select the count to see the rest in quick settings. Switch on *An arrow for the other tray icons* there to open all that are not pinned
in a small panel at the bar instead. Drop an overflow icon on the middle of a visible icon to swap them, or between icons to insert it.
To replace a pin from the bar, drag it onto the centre of an unpinned background icon. Dropping at the edge still unpins it.
In the arrow panel, drag an icon to *Hide this icon* to hide it from both places. The pin button opens the list where you
can bring it back. Select *Memory* next to it to see which programs are using the most memory.
If an app started with Windows but its icon is missing, try **Refresh** under *Settings → Islands → Tray icons*.
Check the hidden icons there too.

For a notification at the top centre without moving the bar, choose *Settings → Notifications → Show new ones → Top island*.
Click *Preview* to try it. Point at the island to keep it open, or use the down arrow to read a saved message in full.
The island leaves no space behind when it disappears. The pill on the bar still works independently.
For a larger banner, choose *Card*, pick one of the six positions and click *Preview*. Turn on *Pulse the card outline*
for a brief highlight when a new message arrives.

With a bar on multiple screens, choose a display by name under *Settings → Notifications → On which screen*.
Smooth keeps popups and login codes off the other screens, even if the chosen display disconnects.
Reconnect it or choose *All screens*, *Main screen* or *The one in use* to change where they appear.

If a message shows twice, as a banner of Windows and in Smooth, choose one of them under *Settings → Notifications*. To keep Smooth’s message,
switch on *Hide the banners of Windows*. To keep the banners, set *Show new ones* to *Off*. If you turn off the banners of an app in Windows itself,
leave its notifications in the notification center on: Smooth reads them there.

### If a thin line appears under maximised windows

For a fixed bottom bar on every display, open *Settings → Bar → Display*. With *Keep space for the bar*
enabled, try *Avoid the white line under maximised windows*. This keeps the Windows taskbar reservation
instead of asking Windows for an auto-hide edge. *Flush with maximised windows* adjusts a different gap:
the space between the islands and the window.

### If Microsoft Pinyin shows no candidates

Quit Smooth and try typing Chinese in Notepad. If the list is still missing, open Windows Settings →
Time & language → Language & region → Chinese (Simplified) → Language options → Microsoft Pinyin →
Keyboard options → General. Under *Compatibility*, try *Use previous version of Microsoft Pinyin*.
This affects all apps. Turn it back off to return to the current input method.

## Your taskbar always comes back

Replacing a part of the system is only acceptable if it can never leave you without one.

- What the taskbar was like is written down **before** it is hidden.
- A second, tiny process waits for the first. When Smooth quits, crashes or is killed, even together with its process tree, that one
  puts the taskbar back. After a crash it also starts Smooth again, unless it had been running for less than a minute.
- No system file is touched, nothing is injected into other programs, no administrator rights are needed.
- If all else fails: `smooth --restore`.

## Getting it

Download `smooth.exe` from the [latest release](https://github.com/nsmao-com/nice-smooth/releases/latest), or `smooth-arm64.exe` for a PC with
an ARM processor. It is one file:

```powershell
$ErrorActionPreference = 'Stop'
# Choose one:
.\smooth.exe --try           # beside the Windows taskbar, no keys taken
.\smooth.exe --keep-taskbar  # keep the Windows taskbar and use your Smooth shortcuts
.\smooth.exe                 # use saved settings
.\smooth.exe --install       # copy to your programs, with a shortcut
```

The last one is also a button under *Settings → General* while Smooth is not installed.

For native taskbar widgets, quit the running copy first and start with `--keep-taskbar`.
Windows keeps the tray. Put Smooth on the opposite edge so the bars do not overlap.
This choice survives an in-app update or crash restart but does not change your saved
preference for normal launches or sign-in. With both switches, `--try` takes precedence.
For a separate profile, put `--data-dir "D:\My Smooth"` before the switch. Use the same
folder with `--quit` to close that copy.

The file is not signed, so Windows may warn about it the first time. To build it yourself, get [Rust](https://rustup.rs) and the
Visual Studio C++ build tools, and run `cargo build --release`; the program is then in `target\release`.

**If Microsoft Defender calls it a trojan**, first check that your file is the published one. In PowerShell, this should print the sum
that the [release page](https://github.com/nsmao-com/nice-smooth/releases) shows next to the file:

```
(Get-FileHash .\smooth.exe -Algorithm SHA256).Hash
```

If it differs, do not run the file. If it is the same, you have the published file, and Microsoft can look at it again: send it as
a [suspected false alarm](https://www.microsoft.com/wdsi/filesubmission), with the name Defender gave. Names that end in `!ml` come from
machine learning and not from a known virus, but only Microsoft can take the detection back. Please leave Defender switched on.

To verify that GitHub built the executable from this fork, run:
`gh attestation verify smooth.exe -R nsmao-com/nice-smooth`.

`--quit` ends it, and `--uninstall` (or *Installed apps* in Windows) removes it, with everything it added elsewhere. Settings, to-dos and the rest live in
`%LOCALAPPDATA%\Smooth`; `config.toml` can be edited by hand, and a change counts as soon as the file is saved. They are only deleted if you say so.
*Settings → Privacy* writes the settings into a file for another PC, and reads them from one.

Needs Windows 11, on x64 or ARM64. So far it has run on one build of Windows, 26300.

If you run Smooth on Windows 10 and see a black screen after S3 sleep, try setting
`release_on_sleep = true` under `[general]` in `config.toml`. This experimental workaround
hands the taskbar back to Windows for sleep and waits five seconds after wake before
rebuilding Smooth. It is off by default and has no effect on Windows 11.

Start also understands calendar time zones. Try `09:00 America/New_York to Asia/Tokyo`
or `time in Nepal Standard Time`. Use a Windows time zone ID or a supported city;
the conversion follows the source city's current date and daylight saving rules.

**Updates** come from inside. When there is a new version, the pill says so; a click shows what is new, and *Update now* brings
it. Smooth is back within a second or two, with the timer still running. If the new version does not start, the old one takes its place
again. Nothing is installed without that click, and *Settings → About* has a switch to stop looking.

## What it costs

Release build, Ryzen 7 9800X3D, Radeon RX 7900 XTX, Windows 11 build 26300, December 2026:

| | |
|---|---|
| Program file | 3.2 MB, nothing beside it |
| From starting it to seeing the bar | 120–150 ms |
| Private memory, one 1080p screen | 25 MB; 36 MB after Start has shown its apps |
| Private memory, three screens | 37 MB |
| Processor while nothing is touched | 0.4–0.9 % of one core (of sixteen), with the memory, processor and disk islands on |
| The guard process | under 1 MB |

The interface sleeps between events, and the compositor moves things at the refresh rate of each screen without it. Processor
time at rest comes from reading the load for the islands every two seconds, and from the sound wave while music plays.

## Privacy

There is no telemetry and no account. One thing is on from the start, and can be switched off under *Settings → About*: a few times a
day Smooth asks GitHub whether there is a new version. GitHub sees what it sees of every visitor, an address and the name of the program. Everything
else talks to the network only once you switch it on:

| | |
|---|---|
| New versions | nothing about you or your computer, to [GitHub](https://github.com/nsmao-com/nice-smooth/releases) |
| Weather, and the air if you ask for it | what you type to find your town, then its coordinates, to [Open-Meteo](https://open-meteo.com) |
| GitHub activity | your public contributions page, once you enter a user name |
| Calendars | the `.ics` addresses you add |
| Lyrics | title and artist of each song you play, once, to [LRCLIB](https://lrclib.net) |
| AI plan limits | the `https://` addresses you add and, if enabled, OpenCode Go and Muse Code through your selected CLIs |

Login codes are found by looking at notifications on your computer, stay there, and are never written to the disk unless you
pin one. The clipboard list, pictures included, is a folder on your computer and nothing else. It can be switched off, and
leaves out what password managers mark as private, and text that looks like an access key. AI plan limits come from files T3 Code, the Claude app and Codex keep on
your computer and from the status line of Claude Code, which you can connect and disconnect in the settings; Smooth never
signs in anywhere for them. The pictures of people in notifications come from the list of notifications Windows keeps, which
is only read while the home panel, the pill or login codes need it.

## Limits from anywhere

Open **AI limits** on the bar and click a session or week to see the percentage readings Smooth has received.
Use **Refresh** to reread enabled sources, including Magpie, and bypass the five-minute cache for custom HTTPS sources.
Point at the graph for a value and its local time. The line stops at the latest reading; the clock marks the next known reset.
For longer limits, **Last 5h** zooms in on the same limit. It does not switch accounts or fetch more data.

Under *Settings → AI limits → Accounts*, use the arrows to move accounts up or down.
The panel keeps accounts from the same provider together, ordered by the first account in each group.
This changes the display order, not the order in which Magpie routes requests.
Choose *Display → Names and icons* to see both on the bar.

Click the link icon beside an account, enter an HTTPS address or the full path of an
existing .exe on a local fixed drive, and press Enter. Click the account heading in the
limits panel to open it. Clicking a usage bar still shows its history. Clear the field
and save to remove the link. Usage reports cannot set destinations.

The tick on a limit bar marks the time elapsed in the current period. Green means you have used
less than an even share, yellow means you are on pace, and red means you are spending faster.
The colours mean the same thing whether you show the amount used or the amount left.

**Gemini:** Turn on *Settings → AI limits → Gemini · Antigravity Tools* to show the active account's
five-hour and weekly limits. The switch is off by default. Smooth reads the local cache in
`%USERPROFILE%\.antigravity_tools` (or `ANTIGRAVITY_TOOLS_HOME`), without signing in or calling Google.
If no account is selected, only a single enabled account is unambiguous. Older caches show the model
with the least remaining quota. After a reset, refresh in Antigravity Tools first, then in Smooth.
The Antigravity editor alone does not provide this cache.

History stays in memory by default. Enable **Keep limit history** in AI limits settings to keep it across restarts.
The local `limit-history.json` stores numeric IDs, percentages and times for up to 32 days, without account names or
source URLs. Switching it off clears the saved history. A new reset period or Codex sign-in starts a new series.

**OpenCode Go:** In *Settings → AI limits → OpenCode Go*, choose a trusted, signed-in
`opencode.exe` or `opencode-cli.exe`. Smooth runs `api GET /api/experimental/usage/limits`
in the background to show the workspace's five-hour, weekly and monthly limits.
The CLI handles authentication. Automatic queries run at most once every five minutes;
**Refresh** queries immediately. **Reset** stops queries and removes the current reading.
This is off by default and independent of the OpenCode Quota plugin.

**Muse Code:** In *Settings → AI limits → Accounts*, select a trusted `muse.exe`
(1.4.13 or later) after signing in to the CLI. Smooth runs `muse usage --json`
to read session and weekly usage and reset times without starting a model turn.
This is off by default. Automatic checks run at most every five minutes, independently
of OpenCode Go. Use **Refresh** to check now or **Reset** to stop checking.

**OpenCode Quota:** Enable it under *Settings → AI limits* or paste the full path of the
`opencode-quota` folder or its `settings.jsonc` file into *Something else*. Smooth pairs enabled
local estimates with the plugin’s v6 snapshot. Run OpenCode first if the snapshot has no readings.

*Settings → AI limits → Something else* accepts a local JSON or JSONC file or an `https://` address.
Local `.jsonc` files can contain comments and trailing commas. HTTPS responses must be JSON.
Removing a source clears its readings and cached response immediately. Adding it back requests fresh data.
For example, write this to a file and paste its path:

```json
{
  "name": "Budget",
  "id": "work-1",
  "currency": "USD",
  "days": { "2026-12-24": 0.40, "2026-12-25": 1.20 },
  "windows": [{ "label": "Tokens", "used": 40, "of": 200, "resets_at": "2027-02-01", "minutes": 43200 }]
}
```

`used` is a percentage unless there is an `of`. `resets_at` is a date or Unix seconds, `minutes` is how long the limit runs; both
may be left out. For several accounts, give a list of these, or `{"accounts": [...]}`. The file is read again every few minutes.
If every window has a label, *Session* shows the first and *Week* the second (or the first if there is only one).
Their actual durations still control reset progress. If any window is unlabelled, only unlabelled windows
represent the account: *Session* uses the shortest and *Week* the one closest to seven days.
*The most used* always picks the highest eligible percentage.

If limits update independently, set `seen` on each window to its reading time in Unix seconds or ISO 8601.
Otherwise the window uses the account's reading time. A partial update keeps missing limits until their known reset.

For a balance without a limit, use `{"name":"Budget","balance":3.3189,"unit":"USD"}` or a formatted
balance such as `"$3.32"`. A three-letter `currency` takes precedence over `unit` for both balances and daily spending.

Give each account a unique `id` within its source to keep its visibility and history when you rename it.
Use 1–128 ASCII letters, digits, hyphens or underscores. A missing or invalid ID keeps the old name-based identity.
Adding an ID to an existing account starts a new history and may require choosing where to show it again.

To see daily spending, put the amount for each local calendar date in `days`. Use nonnegative numbers, not cumulative
totals. The chart shows up to 14 days ending today. Point at a bar for the date and amount. A dot means no reading;
a short line means zero. Omit both `currency` and `unit` for counts instead of money. The chart does not change the limit or the balance.

For Magpie, open *Settings → AI limits → Usage and cost* and refresh. With two weeks of daily data, select *14 days*
to compare spending by provider. These are gateway totals across accounts, not the charges of an individual account.

## Local AI sessions

Choose *Settings → Notifications → Local AI sessions → Top island*. **When needed** shows questions,
permission requests and failures; **Also when done** adds completions. This doesn't move ordinary notifications.
Open *AI limits* on the bar for the session list. Waiting sessions come first. Switching this setting off
clears the list and stops accepting events.

The counts beside your limits show requests for permission (shield), questions (?), unread failures (!)
and unread completions (dot). Click a count to expand the session list. Use the check beside a result
to mark it as read. A request stays visible until the original tool changes its status.
The bar never shows session text, and displays with private previews hide the counts too.

In your agent's command hook settings, use the absolute path of the same Smooth executable that is running.
For Claude Code, use `smooth.exe --agent-event claude` for `UserPromptSubmit`, `Notification` (permission
and idle prompts), `Stop`, `StopFailure` and `SessionEnd` where available. For Codex, use
`smooth.exe --agent-event codex` for `UserPromptSubmit` and `Stop`. Register both start and stop to distinguish
successive turns. These commands take JSON on standard input, keep only the session ID, project folder name and
event type, and never return an approval or write a transcript. A stop means the turn ended, not that its work passed.

To try a custom event in PowerShell 7, with Smooth on your PATH:

```powershell
$ErrorActionPreference = 'Stop'
@{agent='Editor'; harness='Terminal'; session_id='demo'; project='website'; status='waiting_input'} |
  ConvertTo-Json -Compress | & smooth.exe --agent-event
```

Send one UTF-8 JSON object per invocation. Use the same `agent`, optional `harness` and `session_id` for
`working`, `waiting_input`, `waiting_approval`, `completed`, `failed` or `idle` (remove).
Optional fields: `project`, `message` (shown in the panel), `timestamp` (Unix seconds, at most two minutes old),
`window_pid` and `window_handle` (decimal). A click switches only to a unique listed window matching the supplied
PID and optional handle. Without one, the notification opens the session list. Verify requests in the original tool:
any local program at the same privilege level can send a display name. Never put secrets in these fields.

Smooth retains at most 24 sessions in memory, removing ended turns after 15 minutes and inactive sessions after
8 hours. The generic command exits with code 1 if input is invalid or the running copy cannot accept it.
Hook adapters exit silently even when Smooth is unavailable.

## Known limits

- Virtual desktops and Win+Tab stay with Windows. The island for them presses its shortcuts, which does nothing while a program that runs as
  administrator is in front.
- Night light has no public interface. Its tile switches it as long as Windows writes it down the way it does today, and
  otherwise opens the page Windows has for it. Casting has none either, so that tile always opens the page.
- While a program that runs as administrator is in front, Windows keeps its keys from normal programs, and some games do the same. The Start
  menu of Windows may be seen there for a moment before the one of Smooth takes its place, and Alt+Tab is the one of Windows.
- Some parts have only been tested with made-up data, because the computer they were written on does not have the hardware:
  battery, laptop brightness, joining a Wi-Fi network.
- Touch screens have been tried on one computer only. Not tried at all: input method editors, games in exclusive full screen.

## The code

| | |
|---|---|
| [`crates/motion`](crates/motion) | springs that can be interrupted at any moment |
| [`crates/shapes`](crates/shapes) | colours, palettes from a wallpaper, rectangles |
| [`crates/compose`](crates/compose) | glass, shadows, text and springs on the Windows compositor |
| [`crates/core`](crates/core) | everything decided without asking Windows; fully unit-tested |
| [`crates/platform`](crates/platform) | windows, sound, media, notifications, network, taskbar |
| [`crates/shell`](crates/shell) | the program |

[docs/DESIGN.md](docs/DESIGN.md) explains how it works and why. [CONTRIBUTING.md](CONTRIBUTING.md) says how to change it.
The film and the banner above are code too: see [`film`](film).

## Licence

The program is free software under the [GNU GPL, version 3](LICENSE). `motion`, `shapes` and `compose` can be used in anything, under
MIT or Apache 2.0. Weather data by [Open-Meteo](https://open-meteo.com), CC BY 4.0.

Smooth is an independent project, not affiliated with or endorsed by Microsoft. Windows is a trademark of Microsoft.
