# Changes

What is under a version here becomes the text of its release, and what the program shows before it updates. So it is written for
those who use Smooth: what they will notice, in plain words.

## 0.6.79

### Nice Smooth

- Taskbar islands keep accepting clicks across tiny fractional-scale gaps, while preview cards stay in opening order instead of jumping when another window is activated (#2494, #2457).
- Preview cards with missing opening metadata stay after known windows, so a late Windows event cannot put an unknown window first.
- Pinned Start shortcuts and custom app icons keep their real artwork when Windows changes the casing of an app ID; `.lnk` icons are used as a fallback (#2452, #2418).
- Quick Add normalises timer forms such as `1:60`, `0:90` and `1:00:60` into their actual durations instead of rejecting them (#2489).
- Notifications with no display name now show a stable sender derived from their AUMID instead of a blank header.
- The font picker adds a direct “Get more fonts” action for the Microsoft Store alongside local search and Windows font settings.

## 0.6.78

### Nice Smooth

- Hover Quick settings and screenshot panels stay open while the pointer crosses the empty gaps between their buttons, so every action remains clickable (#2096).
- Restoring a minimised WebView2 or Tauri window gives its editor focus again after Windows finishes activation, keeping IME candidates beside the caret (#2086).
- Selected islands can follow the opposite screen edge without losing their saved position or independent clock.
- File drags keep Smooth covering the native taskbar until the drop is complete.
- Tray icons survive a brief remove/re-add and refresh their artwork after Explorer handovers.
- Quick settings can eject removable drives and refresh their disk list without leaving the panel.
- Window previews activate the exact card that was clicked, including multi-window remote-control clients.
- Win key replays and tray recovery are coalesced so Explorer handovers do not duplicate icons or steal the next shortcut.

## 0.6.77

### Nice Smooth

- Set Gap to maximised windows to Automatic to match the distance to the screen edge, up to 4 px. With the bar at the edge there is no gap. Saved 1–4 px choices still work (#2486).
- At fractional display scales a 4 px gap no longer picks up an extra pixel below a maximised window (#2486).
- Window titles leave room for the pill when Reserve width is on. Starting music no longer shifts the app buttons, and opening a wide panel shortens titles before moving icons off screen (#2485).
- With only one ordinary Edge or Chrome profile open, its windows share the pinned browser button. Separate profile pins and installed sites stay separate. When available, the profile handles new windows, dropped files and its jump list (#2471, #2487).
- Programs listed by Windows with a folder ID can use the icon in their executable instead of a blank icon (#2466, #2484).
- The network icon follows changes to the IPv4 default route, including VPNs that split it in two, without triggering a Wi-Fi scan (#2376).
- Quick settings recognises more active app-managed VPN adapters, including Cloudflare WARP, Cisco AnyConnect and GlobalProtect. Use the VPN app to disconnect them (#2292).
- Search for Windows settings in Start by pinyin or initials, including keywords such as `shuaxinlv` for 刷新率. “Virtual desktops” also finds Multitasking (#1828).
- The timer in Start and Home rejects seconds above 59 in `1:60` or `1:90`. Use `90s` for 90 seconds or `90:00` for 90 minutes (#2489).
- Chinese timers understand “半分钟” and “两分半”. Quick Add accepts short minute units in reminders such as “一小时二十分后出门”.
- Timers read mixed digits in seven more Indic scripts, including Tamil and Gujarati. An unsupported digit no longer silently shortens a countdown (#2426).

## 0.6.76

### Nice Smooth

- Start with `--keep-taskbar` to keep Windows taskbar widgets and your Smooth shortcuts for this session. Quit the running copy first. Updates and crash restarts keep the choice; ordinary launches use your saved settings (#2315, #2406).
- Hovering over Shut down or sign out no longer swallows Win+X shortcuts. The first U opens the keyboard menu; a second, separate U selects Shut down (#2481, #2460).
- Left-to-right previews keep windows on vertically stacked monitors together, even when both screens start at the same horizontal position (#2258, #2311).
- Choose a classic, capsule, segmented or upright battery in Islands → Power and devices. The new styles distinguish charging from being plugged in without charging on the bar and in Quick settings (#2483).
- Show power changes beside the battery or in the pill for 4, 6, 10 or 20 seconds. Automatic keeps the old timing and placement. Choose the pill to see alerts without a battery icon on the bar (#2425).
- A battery that cycles between 99% and 100% while plugged in reports full only once per charge (#2425).
- Waking or unlocking no longer replays routine power changes in the first four seconds. Low-battery warnings still come through (#2425).
- Get low-battery warnings for 2.4 GHz receivers through your configured BatteryHub reader. Sleeping and charging devices do not trigger them (#819).
- Mute a single mouse, headset or controller without hiding its level. Bluetooth and receiver devices with the same name have separate switches (#819).
- Set Low device battery to On to keep watching for low levels without showing the rings, or Off to keep the rings without warnings (#819).

## 0.6.75

### Nice Smooth

- Use the arrow beside a to-do to read the full text in Home or in the separate list. Scroll the text without moving the buttons (#2480).
- Edit a to-do in place without changing its date, completion state or the draft for a new task. Enter saves and Esc cancels.
- Copy the whole to-do without putting its contents in a banner or synced clipboard history.
- Set the session and weekly limits of a custom AI account by listing them first and second. Every window must have a label. Automatic providers keep their usual rules (upstream PR #2479).
- The AI limits island counts local tools waiting for permission or an answer separately. Click a count to open the sessions. Private displays hide the counts (inspired by #1231).
- Completed and failed local sessions keep an unread indicator after their banner disappears. Mark individual results as read without dismissing other tasks.
- Schedule a calendar event relative to now with “半小时后开会”. Even across midnight, the delay starts when you submit it.
- Quick Add understands next week in Chinese: “下周五下午三点复盘” schedules Friday of the following week, not the nearest Friday.
- “中午11:30” now means 11:30 in the morning, just like “中午十一点半”.
- Start and the timer field understand Chinese durations such as “二十五分钟”, “半小时” and “一個半小時”.
- Quick Add recognises Arabic times including “3 العصر”, “7 الصبح” and “8 بالليل”, with Western or Arabic digits (upstream PR #1875).
- Start a countdown with “مؤقت ٢٥ دقيقة”, or type Arabic or Persian digits directly in the timer field.

## 0.6.74

### Nice Smooth

- Ordinary Microsoft Edge profile windows now use the existing pinned browser button. Separately pinned profiles and installed web apps keep their own buttons (#2471).
- Start no longer picks an uninstaller when equally good matches disagree, even if the first two registry entries are duplicates (upstream PR #2472).
- With Skip secrets enabled, copying a certificate bundle with a private key after a certificate or EC parameters no longer adds it to clipboard history (upstream PR #2473).
- In AI limits → Display, show account names and icons together on the bar (upstream PR #2474).
- Use the arrows in AI limits → Accounts to put your most important accounts first. This does not change routing in Magpie (upstream PR #2476).
- The tick on each AI limit bar shows your pace: green for slower than budgeted, yellow for on pace and red for faster (upstream PR #2478).
- Set a link beside an AI account to open an HTTPS page or a local program from the card heading. Click the usage bars to see trends as before (upstream PR #2475).
- After the last break, click Focus in the alert to start another session. Ordinary countdowns still offer five more minutes (upstream PR #2390).
- Start respects the Windows setting to hide your account picture and name. The account button still opens your settings (upstream PR #2317).
- An idle window reporting 0% no longer hides another window’s download on a grouped button or lingers in Progress. Paused and failed jobs still show up at zero (#2366).

## 0.6.73

### Nice Smooth

- Show the hottest disk or choose a physical drive under Islands → Disks → Temperature. Partitions share a reading. Point at a drive for extra sensors where Windows reports them (upstream PR #2464).
- Smooth now recognises WebDAV and other redirected drives that Windows lists as local, keeping remote lookups off the local disk path (upstream PR #2464).
- Network shows the adapter’s link speed separately from actual traffic, including different upload and download rates (upstream PR #2450).
- With data usage enabled, reset the session counter to measure a transfer without losing your daily, weekly or monthly totals.
- Switch between MB/s and Mbps in the network panel. The bar follows your choice.
- Compare the last seven days of traffic in Network. Point at a day to see its downloads and uploads.
- Memory shows how much memory Windows has committed and how close it is to the limit.
- Processor shows live process, thread and handle counts above the busiest programs.
- Old search choices gradually lose their influence, so Start adapts when you change apps (upstream PR #2470).
- After you choose a program by its file name, Start can find it from the first letter even if its display name is in another language. Try `cmd`, then `c`.

## 0.6.72

### Nice Smooth

- Hide window titles above live previews in Apps and windows. Point at a thumbnail to read its title. Private screens still hide window names (upstream PR #2461).
- Choose compact spacing to fit more of each window into its preview without shrinking the close, pin or minimise buttons (upstream PR #2461).
- Choose a minimum pill width of 220 or 340 px, or leave it on Automatic. On the bar, apps get space first. A dot or a folded album cover stays small (upstream PR #2461).
- Point at a shortened app name in Start to see the full name, including any name you gave it (upstream PR #2462).
- Long tooltips now wrap to fit narrow screens, and multi-line tips have room for more than one line.
- A custom icon on one Command Prompt window no longer becomes the icon of the whole group. Previews and Alt+Tab can show each window’s own icon (#2466).
- A panel or menu on another screen no longer keeps an auto-hidden bar open after the pointer leaves (#2467).
- Bars shown temporarily with Win+T now time out independently. Using one screen no longer extends the timer on the others.
- Playback keys reach Windows even when a Smooth panel has keyboard focus (#2463).
- Notification links to Windows Settings can no longer pass extra arguments to a custom settings program (upstream PR #2469).

## 0.6.71

### Nice Smooth

- Window titles now use the space left by the other widgets on their own row, instead of disappearing at 42% of the screen width. Icons still come first (#2458).
- Short window titles give unused space to longer ones, without changing width when you switch focus (upstream PR #2338).
- Point at Wi-Fi, volume, battery, Do Not Disturb, microphone or camera for its own status, even with compact icons (upstream PR #2320).
- Turn off the sliding hover highlight under Appearance → Animations without losing icon zoom or keyboard focus (upstream PR #2321).
- Choose a monochrome battery icon on the bar without changing low-battery alerts (upstream PR #2316).
- Click a running program in the process list or resource rankings to switch to its window on this desktop. Right-click for actions (upstream PR #2330).
- Open a program’s own tray menu from its process menu when Smooth can identify a single matching icon.
- Turn on Chinese holidays and make-up workdays under Weather and accounts → Calendars. The month and week show 休 for days off and 班 for make-up workdays from compatible calendars (#2459).
- Subscribe to the community-maintained ShuYZ calendar in one click, or use a local .ics file. Turning on the markers alone does not subscribe you.
- Refresh calendars on demand and see which subscriptions are up to date, using a saved copy or unavailable. A download missing its calendar header no longer replaces a good copy.

## 0.6.70

### Nice Smooth

- Open an app’s own tray menu directly by right-clicking its taskbar button. Enable this in Apps and windows; Shift+right-click still opens Smooth’s menu. Smooth keeps its own menu when it cannot identify a single owner (#2453).
- Open the Windows network list from Wi-Fi for Phone Link’s Instant Hotspot, even while scanning. The phone button opens pairing settings (#2454).
- Right-click a saved Wi-Fi network to see its actions without connecting. Manage saved networks from the same row (upstream PR #2318).
- Wi-Fi actions now stay tied to the network and profile you pressed, even if the list reorders before you release.
- A delayed Disconnect request no longer disconnects a different network you just joined.
- When two Wi-Fi profiles share a name, the connected profile supplies the signal strength and actions, even if another signal is stronger.
- Choose a signed-in Muse Code CLI under AI limits to track session and weekly usage and reset times. This stays off until you choose the program (upstream PR #2455).
- Smooth yields to screenshot tools such as Snow Shot when they reuse a capture window below the taskbar (#2370, upstream PR #2448).
- Tray apps that request their own hover panel no longer get a Smooth tooltip over it. Apps that request a standard tooltip keep it (#2457).
- If a tray icon changes owners or its callback changes under a stationary pointer, hover now follows the new registration without waiting for another mouse move.

## 0.6.69

### Nice Smooth

- Adjust *Hover background* from 0 to 100% for Start and app buttons. Turning it down leaves icon magnification, clicks and keyboard focus alone (#2451).
- Start hides the trailing .lnk on shortcut names supplied by Windows. Your own aliases stay as written (#2452).
- Shortcuts without working artwork now try the local target's icon before falling back to a generic file icon (#2452).
- Rescanning apps also refreshes stale icons for pinned shortcuts outside the installed app list.
- Importing Windows Start pins keeps separate shortcuts to the same app when they carry launch arguments.
- Choose *Card* under Notifications to place a banner at the top or bottom centre as well as in any corner (upstream PR #2444).
- Preview a card at the selected position and on the selected screen without dismissing a real message.
- Optionally light up a new card's outline once. The effect stays off in power-saving, reduced-motion and high-contrast modes (upstream PR #2444).
- Drag a tray icon onto *Hide this icon* in the overflow panel. Use *Pin icons* to bring it back (upstream PR #2445).
- Open the memory monitor directly from the tray overflow panel, even without a memory island on the bar (upstream PR #2445).

## 0.6.68

### Nice Smooth

- In Win+V, press Ctrl+1 through Ctrl+9 to paste one of the first nine entries. The numbers follow the list even after a search or a filter (upstream PR #2440).
- If you copy something else or leave the destination while Smooth is waiting to paste a single entry, it cancels the pending paste.
- Clipboard history gives Snipping Tool time to save a screenshot before opening the clipboard. Copying ordinary text still uses the short delay (#2213).
- Type two or more characters in Start to find open windows by app name, alias or title. Chinese names also match pinyin and initials (upstream PR #2441).
- A keyboard remapper replaying the Win key immediately after release no longer opens Start and closes it again (#2068).
- Notifications keep their message and sender image when quoted text inside another attribute looks like a placement or image path (upstream PR #2349).
- Pasting long text into Smooth no longer leaves half a flag or a broken emoji at the character limit (upstream PR #2352).
- In All apps, folders such as Cafe and Café keep their own shortcuts even when they sort together (upstream PR #2351).
- Start skips commented-out Steam library paths and game names (upstream PR #2350).
- If a day is missing from the weather forecast, Smooth no longer shows another day's sunrise or sunset in its place (upstream PR #2353).

## 0.6.67

### Nice Smooth

- Drag an app from All apps or a Start search result onto the desktop to create a shortcut without moving the original (#2439).
- Adjust Start's height without widening it. The list can use up to the available screen height, even when searching (#2443).
- Page Up and Page Down in Start search now follow the number of full rows in view instead of always jumping seven results.
- Smooth retries missing notification-area icons when an app registers them late or uses a child window for updates (#2437, #2415).
- If a maximized window stays in front after you choose another one, Smooth can try once more unless your input or the foreground has changed (#2436).
- Keep Smooth's Alt+Tab previews but let Windows activate the window you choose. Turn this on in Apps and windows → Switch windows (#2442).
- Filter the switcher by pinyin or initials of app names and visible window titles. Home and End select the first and last matches.
- In the local font list, search by pinyin or initials such as wryh for 微软雅黑. Exact family names still come first.
- Settings search understands pinyin, initials and mixed words such as rwl 阴影. Press Down or Enter to focus the first matching group.
- Ctrl+F selects the current search in Start, Settings, the font menu or clipboard history.
- Navigate long menus and font results with Page Up, Page Down, Home and End.
- Arrow keys no longer get stuck on border width, recent app count or taskbar text size. Home and End reach the limits of a Settings slider.

## 0.6.66

### Nice Smooth

- In Bar → Layout, keep the islands separate over a full-width background. Match follows areas of window colour, Fade blends into the wallpaper, Dock adds a rounded base and Frost uses blurred wallpaper. Original still joins the islands (#2393).
- Right-click the bar and choose Processes to compare CPU and memory by program. Sort by a column, show only open apps or pause the readings while you inspect a row (#2427).
- End task on the bar targets one identified process, not every process grouped with it. When the target is unclear, use Close or Close all windows instead (#2433).
- Shift-right-click a tray icon to end its task only if the icon still belongs to the same running process when you click.
- Late icon updates no longer put the previous program’s icon on a new window with a reused window number.
- Apps sharing a launcher no longer inherit another process’s last window title match.
- A launcher named Update.exe higher up the folder tree no longer groups unrelated tools under one taskbar button.
- Apps such as Discord can match their pinned updater shortcut even before they report an app ID, when the installation and program name identify a single pin (#2137).
- Rounded glass edges leave a pixel of room for the outline to reduce thin seams at high display scales (#2417).
- If Smooth misses the release of a Windows key it intercepted, continued typing no longer keeps turning letters into shortcuts indefinitely (#2434).
- Locking the PC or putting it to sleep cancels an unfinished window switch and clears held shortcuts so the next digit or function key reaches the app (#2434).

## 0.6.65

### Nice Smooth

- Network arrows match their graph lines. Changing adapters or reconnecting starts a fresh graph without losing daily totals (#2420).
- Choose a trusted OpenCode CLI in AI limits to see OpenCode Go's five-hour, weekly and monthly limits. This is off by default and separate from OpenCode Quota (#2419).
- Start search and file previews use the local icon specified by a shortcut instead of a blank document when available (#2418).
- Start finds game shortcuts from Epic, GOG, Ubisoft, Battle.net and EA even when Windows leaves them out of All apps.
- Smooth notices edits to existing Start and desktop shortcuts, not just renames or replacements (#2396).
- Type %TEMP%, %APPDATA% or ~/Downloads in Start to open a folder directly, even with indexed file search off.
- In Start, press Ctrl+Shift+C to copy the selected file or folder path.
- Select an .exe file on a drive in Start and press Ctrl+Enter to request administrator access. Other files no longer show the administrator hint.
- In Smooth Run (Win+R), use Ctrl+Shift+Enter to request administrator access. Enter still opens normally (#2374).
- Recall a Run command with the arrow keys, then use Shift+Delete to remove just that entry and return to your draft (#2374).

## 0.6.64

### Nice Smooth

- Choose which Windows shortcuts Smooth handles. Keep the others for Windows or another app without turning the whole group off (#2414).
- For 2.4 GHz device batteries, choose a trusted local `batteryhub-json.exe` in Clock and status. This reader is built separately from the BatteryHub installer. Click the battery rings for details and Refresh (#2408).
- Apps such as WeChat can locate their tray icons before the first click, including on a scaled secondary display (#2412).
- If Explorer takes a while to restart, Smooth waits until it can receive missing tray icons before asking their owners to restore them (#2415).
- When an auto-hidden bar returns, app icons appear with the glass instead of trailing behind it (#2400).
- Short pills stack the volume or brightness percentage above the slider to leave more room for neighbouring apps (#2309).
- Fine wheel movements over one app no longer carry over to the next. Separate window buttons target their own program, and unknown programs cannot change system sounds.
- Smooth checks icon scaling again after displays wake, without closing a newly opened panel on an unchanged screen (#2398).
- AI limits accepts local JSONC files with comments and trailing commas. You can also paste the OpenCode Quota folder instead of the full settings file path (#2134).
- Removing an AI limit source clears its cached readings immediately. The remaining sources keep their own account counts while refreshing.

## 0.6.63

### Nice Smooth

- In the font picker, clear the search and click the gear to manage fonts in Windows. Use Refresh to reload installed families.
- Front first moves only the active window to the front of its preview group. Other windows keep their relative order.
- App icons refresh after shortcut changes settle, even if the application ID stays the same (#2396).
- Smooth checks the Windows taskbar again after a file drag ends, even if its original display was disconnected.
- Tray pins, labels and order follow apps that use temporary window handles as icon numbers (#1654).
- Opening Quick settings or the tray asks again for missing icons without disturbing the ones already shown (#1612, #2394).
- Tray balloons without an owner or a valid icon GUID no longer interrupt real messages (#2402).
- Ordinary messages received while locked wait until you return. A display waking up on the lock screen does not start their countdown (#2401).
- Smooth checks for delayed Windows banners again on unlock, leaving interactive alerts available (#2401).
- After a successful wake rebuild, follow-up display checks no longer repeatedly close panels on unchanged monitors.
- Smooth leaves modified volume keys to other programs, even if you release Ctrl before the volume key (#1681).
- Lossless Scaling can fill a screen without the bar appearing over the game (#1480).
- Screen readers announce when an app needs attention, even without a numeric badge.

## 0.6.61

### Nice Smooth

- Portable data-directory flags now keep settings and temporary files together, and Smooth removes only its own stale temporary files.
- Notification storage is polled reliably while Windows keeps its notification list open, so new messages reach the pill without waiting for a later event.
- Panels that grow out of an island keep the island's button names visible, and the bar rebuilds after Windows unlocks to keep drawing and click regions aligned.
- Dragging files over Smooth keeps the Windows taskbar covered, including during the reveal animation.
- Zero-percent tasks keep their normal running mark, and pale tray cards stay visible on light taskbars.
- Packaged apps without a light icon variant fall back to their regular unplated icon instead of showing a blank or plated card.
- Quick-setting labels no longer clip at the last fraction of a pixel, and segmented controls share room according to the text they contain.
- The focus timer button and settings choices now size themselves to their translated labels, leaving fewer cramped controls in narrow layouts.

## 0.6.60

### Nice Smooth

- Enable Win+R under keyboard shortcuts to open Smooth Run. Type a prefix and use Up and Down to recall up to 16 recent entries. History stays in memory until you exit or turn the feature off (#2374).
- With an empty Start search, press Up to focus the power button. Down takes you back to search without opening the power menu (#2383).
- Opening WeChat from Start, including Recently used apps, now looks for an existing window or a single matching tray session before launching another copy (#2385).
- When Quick settings opens at the pill, the tray overflow follows it too, whether you click the arrow or press Win+B (#2304).
- Flashing tray icons such as WeChat now dim instead of disappearing between flashes (#2382).
- Smooth checks again when a player is slow to share a song title. The music pill can show playback controls even when the player supplies no timeline (#2382).
- Keep the detached pill visible above full-screen apps while the bar stays hidden. Games and private displays stay clear, and notification permissions are unchanged (#2348).
- Waking the hidden bar or moving its input layer no longer brings it in front of recognised screenshot tools (#2370).
- In Start, convert times using Windows time zone IDs and common calendar names, for example `09:00 America/New_York to Asia/Tokyo` (#2305).
- For black screens after S3 sleep on Windows 10, try `release_on_sleep = true` under `[general]` in config.toml. This experimental option returns the taskbar to Windows for sleep and waits five seconds after wake before taking over again (#2386).

## 0.6.59

### Nice Smooth

- Place the pill at the top center of each display, independently of the bar. Choose the pill alone to keep the Windows taskbar instead (#2348).
- Under Apps and windows → Window previews, switch to a list of titles. Keep your sorting, keyboard navigation and window controls without loading thumbnails (#2360).
- Select a display under Bar and fine-tune its scale from 70% to 150%. Automatic follows the general setting again (#2358).
- With the background set to When maximised, the glass expands from a rounded strip and folds back when you restore the window. Reduced motion skips the transition (#2363).
- Open Quick settings and its subpages at the pill, including with Win+A. This choice is independent of where Start opens (#2304).
- Turn off progress bars under app icons without losing unread badges, running indicators or the separate progress island (#2366).
- Before you arrange Start, choose whether to use taskbar pins there. Turn this off for a clean slate or import your Windows Start pins. Existing Start folders stay intact (#2281).
- If a player reports no song duration, the lyrics panel explains what is missing and checks again while you listen. A short preview no longer blocks a lookup for the full song (#2367).
- When a lyrics request fails, retry directly in the player or Home instead of waiting for the automatic retry. Songs with no matching lyrics have a separate message.
- While playback follows the local clock, routine position updates skip repeated requests for media controls and session details. Playback changes and commands still get a full check (#2300).

## 0.6.58

### Nice Smooth

- In Home → Stash and Win+V, use Ctrl or Shift to select several items and copy or paste them together. Text follows selection order. Select files and images separately from text (#2332).
- New configurations use Windows activity records to show microphone use. Smooth no longer opens microphone sessions by default, and existing choices are preserved (#2333).
- Softer shadows around floating panels and the bar reduce dark edges and patches. Offline previews use the same falloff (#2336).
- The white-edge workaround for maximised windows now works with two bars when every display has a fixed bottom bar and space is reserved (#2312).
- When a newly launched app has focus but is hidden behind an ordinary window, Smooth checks its position in the stack once. It leaves always-on-top windows and later selections alone (#2312).
- Under Apps and windows → Apps, choose Minimize all to put away an active group in one click. Click again to restore just the windows put away by that click (#2339).
- Clicking a task button with a pending dialog brings the question forward instead of cycling or minimising. Windows handles switching to the Open With picker (#2340).
- Under Apps and windows → Switch windows, try Let Windows restore minimized windows if a remote desktop freezes after switching back. This also works with Smooth's Alt+Tab turned off (#2344).
- Tray refresh and startup recovery now retry icons whose app registered a callback before the first picture arrived (#2342).
- Choose Bottom center in Start and search to keep Start and search results above the lower screen edge, even with the taskbar at the top or a separate Dock below (#2259).

## 0.6.57

### Nice Smooth

- On wide screens, Settings now puts subcategories beside the main menu. Smaller screens keep tabs above the controls (#2328).
- When you switch categories in the sidebar, each one remembers its last subcategory until you quit Smooth. Choose All to see the whole page.
- Open Islands → Order in this area to arrange enabled islands with arrows, without dragging them on the bar (#1555).
- With two bars, the arrows now move neighbours on the same bar and side. Moving a Dock button no longer swaps it with an item in the top menu.
- Choose One icon under Islands → Meters to fit all your system readings behind one button. Hover for live values or click for the overview (#1539, #2328).
- Show Chinese lunar dates for lunar years 1901–2100 in Home and the calendar, including leap months (#897).
- Compare the selected day with the civil Hijri calendar. Calculated dates can differ from moon sightings (#1842).
- Add Bengali dates using Bangladesh’s 2019 revision. Under Home panel → Calendar you can enable any combination of these calendars alongside Gregorian dates (#1842).
- Choose an alternative date for the bar under Islands → Clock and status. Hover over the clock for today’s calendar comparisons alongside your world clocks, even while browsing another day.
- On short screens, Home and the calendar keep the new event field in reach, even between two fixed bars.

## 0.6.56

### Nice Smooth

- Settings search now shows the category and tab above each group of results. Click that heading to open the matching tab (#2328).
- Choose a 1–4 px gap between floating islands and maximised windows under Bar → Display. Turn on Flush to remove it without losing your choice (#2326).
- Start and the Recycle Bin beside apps now scale more closely with Dock icons. Custom Start artwork keeps its size (#2327).
- Fit fewer apps per row on narrow screens so names stay legible. Pin dragging, Ctrl+arrow moves and A–Z jumps follow the new rows.
- Open This PC from the bottom of Start or by typing its name. Hide the shortcut independently of your personal folders (#2327).
- Right-click the bar and choose Toggle desktop icons to show or hide the icons in Explorer’s desktop view (#2327).
- Pack Wi-Fi, sound and nearby indicators closer together with Compact status icons under Islands → Clock and status (#2327).
- Choose Smaller music text under Islands → Music to shrink song titles, artists and lyrics without changing the rest of the bar (#2327).
- Set a water reminder every 30, 45, 60 or 90 active minutes under Home → Timer and focus. Reminders wait for a free notification slot and respect quiet mode (#2288).
- Caps Lock, Num Lock and Scroll Lock hints now check the actual toggle state on release, so a remapped key that leaves it unchanged stays silent (#2325).

## 0.6.55

### Nice Smooth

- Two fixed bars now pair a top menu bar with a floating, centred Dock. Click the active app's name for its Smooth menu. Prefer the old full-width bars? Choose Classic under Bar → Position.
- Settings now has tabs within each category. Go straight to Window previews, Tray icons, Dynamic Island or Music, or use All and search across groups.
- Right-click the background of a clock, music player or other supported island to jump to its settings tab. The existing Configure command still takes you to its position on the bar (#1927).
- Hover over the clock to see up to three other time zones and their current UTC offsets. Choose them in Islands → Clock and status. Windows supplies the daylight-saving rules (#2305).
- In More apps, moving between window previews no longer repeats the full opening delay. Your chosen delay still applies to the first preview (#2304).
- Older tray apps that read the pointer position from the Windows message queue get a fresh position for their context menus (#2303).
- Start can match hiragana to katakana and search Korean app names and aliases by their initial consonants (#2090).
- When Smooth takes over from Explorer, maximised windows now refresh their edges to clear a leftover taskbar gap without moving or taking focus (#2308).
- Volume and brightness controls shrink to fit a short pill before pushing nearby apps aside (#2309).
- The music pill keeps room for lyrics while they load, so the bar shifts less when the first line arrives (#2306, #2233).

## 0.6.54

### Nice Smooth

- If maximised apps leave a thin line above the bar, try “Avoid the white line under maximised windows” in Bar settings. It keeps the Windows taskbar space when Smooth replaces it and reserves space for a fixed bottom bar on every screen (#1851, #2203).
- Add a movable Search button to the bar. It opens Windows Search or a launcher you choose under General → Programs, independently of Win+S (#2302).
- Show the current input method name beside the language indicator, including in compact mode (#2303).
- Adjust the background opacity of islands you keep visible when the bar hides. At zero, the controls remain visible and clickable (#2293).
- When Wi-Fi has limited access, Smooth distinguishes a possible sign-in page from a local-only connection and offers a sign-in shortcut for the active network (#2295, #2299).
- Start treats arithmetic such as 100-10-20+5 as a calculation rather than a date (#2296).
- Open bracketed IPv6 addresses such as [::1]:3000/app directly from Start (#2297).
- Music progress and lyrics now follow the playback speed reported by the player.
- Smooth groups rapid playback position updates to reduce calls to Windows media services. Play, pause and seek commands still go through immediately (#2300).
- Network, CPU and GPU charts no longer allocate temporary lists of samples on each redraw (#2298).

## 0.6.53

### Nice Smooth

- Choose one of three fixed sizes for Start. Searching no longer changes the panel size in this mode (#2289).
- The glass behind the bar fills the gap where Windows still reserves space for its hidden taskbar, without taking extra room from apps (#2287).
- When scrolling through Alt+Tab, a stationary pointer no longer takes back the selection as cards move. Touchpad momentum is less likely to skip a window (#2060, #2227).
- The input language pill fits its label and updates promptly when you switch layouts several times in the same window (#2291).
- Under Apps and windows, choose whether to open new windows or also bring existing windows to the screen you clicked. Full-screen windows stay put (#2290).
- If Windows locks a file during an update or rollback, Smooth tries to restore the executable at its original location before giving up (#1908).
- When an active Windows VPN uses a separate local phone book, the VPN panel can also find other profiles in that book (#2292).
- A screenshot card now replaces a queued Snipping Tool banner as well as one already on screen. The original notification stays in history.
- Do not disturb and focus sessions keep login codes and screenshots out of the pill. Screenshot previews also respect quiet screen sharing.
- Under Notifications → Sound, choose Windows to hear the system notification sound for new messages. Try it with the top island preview. Off by default (#1913).

## 0.6.52

### Nice Smooth

- In Win+V, search for emoji, revisit recent choices and insert one with Enter without replacing the clipboard (#805, #2082).
- Under Islands, enable **Scroll to adjust player volume** to change only the playing app from the music pill. If Smooth cannot identify the player, it leaves system volume alone (#1773).
- Drag the volume and brightness sliders in the pill. Click the speaker to mute or hold Shift while scrolling to adjust brightness. Short percentages now line up with three-digit values (#1746).
- On Windows 11, headset volume buttons are less likely to flash the Windows slider before the pill appears. On external-only setups the pill also responds at 0% and 100% (#2284).
- When several windows share an app, only the matching minimized window gets the current media artwork in its preview (#2256, #2283).
- A centred Start menu keeps its search field in place as results resize the panel (#2280).
- Start skips opening desktop shortcuts already listed by name, saving work on desktops with many shortcuts (#2285).
- Find a window in Alt+Tab even when the distinguishing part of its title comes after the first 511 characters (#1710).
- Light taskbars keep the original colours of white document icons with coloured tray badges (#1729).
- Removing a calendar subscription clears its cached copy. Local calendar files and offline copies of active subscriptions stay in place (#1706).

## 0.6.51

### Nice Smooth

- Notifications can follow the mouse pointer independently of the active window. If that screen has no bar, a single-screen notice stays on one screen (#2275).
- Pressing Win in a full-screen app checks who handles the key before Windows can briefly show its own Start menu and taskbar (#2270, #2274).
- Keep using the Windows Start menu without bringing its auto-hidden taskbar back over Smooth (#2155).
- The VPN panel lists active third-party VPN adapters. Manage them in their own apps instead of disconnecting an unrelated Windows connection (#1822).
- Repeating Win+P no longer opens Start when the projection panel takes part of the shortcut (#2277).
- The wallpaper watcher releases its Windows handles if it cannot start or stops after an error (#1732).
- Camera and microphone indicators now release their event subscriptions and handles when monitoring stops (#1747).
- All apps and recent apps skip dedicated uninstall shortcuts. Search and existing pins still reach them (#1673).
- In Privacy, turn off **Check microphone sessions** to rely on Windows activity records for the indicator. Some apps may not be listed (#1234).
- In Start, try `time tokyo`, `18:00 UTC to New York` or `18:00 纽约转北京`. Time conversion works offline, shows the destination date and UTC offset, and copies the time with Enter (#997).

## 0.6.50

### Nice Smooth

- After minimizing a full-screen game, pointing at the edge brings back an auto-hidden taskbar again (#2269).
- Use shuffle and repeat in the player when the current app supports them (#2265).
- Pick a wallpaper folder, browse its pictures and import more without overwriting files of the same name (#2254).
- A wallpaper meant for one monitor no longer goes to all screens if that monitor cannot be identified.
- Turn on **Show CPU only on alert** under Islands to see the processor after 10 seconds above 85%. It hides after 30 seconds below 75% once you finish reading it (#1780).
- Enable **OpenCode Quota** under AI limits to see custom local estimates, such as a daily DeepSeek allowance. Refresh the plugin first: its settings alone contain no readings (#2134).
- The VPN panel now finds active Windows connections missing from the saved lists. It won't disconnect a connection it can't identify unambiguously (#2161).
- Quick Add understands spoken Chinese times in both scripts. Try “明晚八点半看电影” for a movie tomorrow at 8:30 pm.
- Portuguese reminders now understand dates and expressions such as “amanhã de manhã às 9” and “ao meio-dia e meia” (#2268).
- If MyDockFinder is already running, Smooth asks before taking over the taskbar. Neither program has to close the other (#2191).

## 0.6.49

### Nice Smooth

- Hold an app over another on the bar to make a folder. Right-click to rename it, take an app out or ungroup it. Start folders stay separate (#2249).
- Each screen showing only its own apps can have its own pins. Drag an app to the other bar or use **Move to screen…**. Bars showing all apps still share their pins (#1911).
- Turn on **New window on this screen** to request a new window when an app is open only on another screen. Apps that reuse their existing window keep it where it is (#2257).
- Choose **Left to right** in **Apps and windows → Window preview order** to follow the positions of your screens and windows instead of the order you clicked them (#2258).
- Under **When in the way**, choose **Only avoid the active window** on any screen. A background window touching the bar will no longer hide it (#2263).
- Paste a full file or folder path into Start to open it, even with file indexing off (#2252).
- In **Start and search**, turn on typing while pointing at Start. Rest the pointer on the button and type or paste to search without a click (#2253).
- Adjust **Taskbar text size** from 80% to 125% under **General** without changing the icons or the size of the bar (#2250).
- Use **Full with tighter spacing** for the same performance readings and charts in less space (#2251).
- Hover highlights now follow the corner settings of the bar and its individual islands, including square corners (#2260).

## 0.6.48

### Nice Smooth

- A pill at the far right or left keeps the edge distance you chose. Reserving room for music no longer pushes the idle pill away from the edge.
- Put the taskbar at the top on one screen and at the bottom on another, or let each follow the main setting (#2239).
- Choose which islands stay visible when the bar hides on each screen, including none (#2248).
- Show all your tray icons on the bar in a compact row. Pins come first, hidden icons stay hidden and extras go into overflow (#2236).
- Tray menus now open clear of the bar on the screen you clicked, including when the bar is at the top (#2234).
- Turn on Win+T in Shortcuts to hide or show the bar. On an auto-hidden bar it gives you a temporary look without getting in the way of full-screen apps (#2235).
- Quick reminders understand more spoken times in Czech, German, Italian, Polish, Portuguese and Russian (#2242).
- A word between “evening” and the time no longer turns an evening reminder into a morning one (#2244).
- See when Do not disturb is on in the status area and next to the idle greeting (#1894).
- Keep the Windows microphone icon from lingering in the tray alongside Smooth’s own privacy indicator (#1823).
- Right-click Start or press Win+X to change the Start icon or restore the original (#1814).

## 0.6.47

### Nice Smooth

- Start opens Documents, Downloads and Pictures in your chosen file manager. Smooth asks Windows where those folders are, even if you moved them (#2247).
- AI limits on the bar fit the digits shown instead of reserving space for 99.9% after every ring (#1641).
- A window whose title fits two apps equally well stays with its current app instead of moving to the other taskbar button (#1600).
- Leave volume keys held with Ctrl, Shift or Alt to Windows and other programs, including laptop brightness shortcuts (#1681).
- Keep words from hidden XML comments out of notifications, including the source, picture and click destination (#1618).
- A notification cannot start a Windows search or a diagnostic tool through a protocol link (#1635).
- Updates use only the matching release file for this repository, version and processor. Smooth no longer looks for a command-line program on the system path (#1634).
- Find songs whose title starts with Video, including when a VEVO channel runs the artist's name together (#1616).
- Settings search understands ss for ß and accents typed separately from a letter (#1599).
- The calculator can use its own results in scientific notation in the next calculation (#1594).
- Large decimal results no longer show extra digits from rounding errors (#1596).
- Quick reminders understand an evening time with minutes, such as “tonight at 8:30” (#1597).
- Recognise a short weekday followed by a time, as in “Dentist wed at 3pm” (#1598).
- Keep “à mon frère” in French reminder titles instead of interpreting “mon” as Monday (#1609).
- Uninstall Windows Installer apps whose registered command leaves a space before the product code (#1606).

## 0.6.46

### Nice Smooth

- Keep the music pill at the same width while pointing at the bar, so a song change does not move the app you are about to click (#2233).
- With the waveform off, short titles no longer reserve room on the right for a missing Next button.
- Switch between Standard and Focus with an optional Ctrl+Win+F9, F10 or F11 shortcut (#1783).
- Turn on small, gradual position shifts for OLED displays. Each screen can opt in separately and the corners stay clickable (#1777).
- Pin separate tray icons from the same app independently when it reuses an icon number in different windows (#2240).
- Choose Invisible for Show desktop to keep its click target without showing the icon, even on hover (#2238).
- Move a centred Start menu up or down within the available space (#2241).
- Choose Categories for All apps in Start. Search and renamed shortcuts still work as before (#2241).
- Keep the Windows taskbar covered when dragging files onto Smooth, resting over an app or leaving the bar.
- Short titles no longer leave a gap after long notification sources. Top island notifications without a message use a smaller single-line layout.
- Prefer the login code over a nearby six-digit order number (#1605).
- Recognise verification codes in more languages, including Greek, Romanian, Arabic, Persian, Thai, Hindi and Bengali (#2243).

## 0.6.45

### Nice Smooth

- The music pill no longer leaves a button-sized gap on the right when a player offers Previous but not Next. Hovering gives the title the extra room.
- Keep two bar arrangements under Bar → Layout. Focus starts as a copy of Standard. Right-click the bar to switch, keeping island positions and per-screen exclusions separate (upstream #1783).
- Switch layouts automatically for a focus timer. The previous layout comes back when you finish or cancel, unless you switched manually (upstream #1783).
- Place volume and brightness feedback at any edge of a full-screen app without bringing up the bar. The pill is still the default (upstream #2230).
- Point at a notification to pause its countdown. When you move away it resumes with the time you had left (upstream #2069).
- Follow a playing session when Windows keeps selecting a paused player, without overriding your chosen source (upstream #2231).
- Long lyrics wrap in Home and the standalone player. Click anywhere on a wrapped line to seek without the list jumping (upstream #2129).
- Keep the song title in the pill while reading synced lyrics in the player. Turn off Lyrics in the pill under Islands.
- Pick a colour for the current lyric in the pill and player. Smooth adjusts it for contrast (upstream #617).
- Move synced lyrics up to three seconds earlier or later in 100 ms steps. Positive values show words sooner without changing playback or seek times.

## 0.6.44

### Nice Smooth

- Move Start into its own island on the left, in the middle or on the right. Choose With apps to put it back (upstream #2226).
- Running indicators stay clear of app icons at the top and bottom of the screen, including when zooming one icon (upstream #2218).
- On narrow screens, leave room for the last app before adding more widgets so the bar keeps even margins.
- Keep windows in their group when Windows briefly fails to report an app or browser profile ID (upstream #2225).
- Right-click an app and choose Tray menu to reach its own commands when a single tray icon can be identified (upstream #2055).
- See Teams availability on the bar using its tray picture. Custom icons still take priority (upstream #2056).
- See volume and brightness beside Home, the player and other panels that replace the pill. Start keeps its own level display (upstream #2089).
- Yearly calendar events can count days from either end of the year, including leap years (upstream #2221).
- The clipboard keeps two pictures separate when only the final pixel differs, even with an odd number of pixels (upstream #2220).
- Show the first timed lyric even when a UTF-8 file starts with a byte order mark (upstream #2219).

## 0.6.43

### Nice Smooth

- Turn on Full width under Bar to let apps fill the space between other islands. Opening a panel uses the spare width first (upstream #2214).
- Move between neighbouring app icons without losing the highlight in the gap. Single-icon zoom keeps its neutral gap (upstream #2171).
- Adjust shadow size from 50% to 200% in Appearance without changing the blur of the glass (upstream #2114).
- Set shadow offset from -12 to 12 px. Zero centres the shadow and negative values move it away from the screen edge (upstream #2202).
- Give shadows their own #RRGGBB colour. Clear the field to return to black (upstream #2202).
- Bar previews made with --render now respect the separate taskbar shadow level, including zero.
- A thin inner outline makes controls easier to distinguish from the glass in Quick settings, Home and Settings (upstream #2211).
- Find Touchpad settings by searching for gestures or a three-finger tap (upstream #2215).
- Keep small differences when subtracting large numbers in the calculator, including 10^15 minus 999999999999999 (upstream #2209).
- Web searches now encode the query directly into one string instead of allocating a string for every byte (upstream #2210).

## 0.6.42

### Nice Smooth

- Set island spacing from 0 to 24 px in Appearance without changing the distance to the edges of the screen or the spacing of app icons (upstream #2202).
- Lower the glass tint to 10% for a clearer view of the background. The slider shows the percentage, and individual islands have a 10% option too (upstream #2207).
- Adjust the glass border from 1 to 4 px. It grows inwards so the bar and its buttons stay in place (upstream #2202).
- Choose Coloured under Border to follow your accent, or enter a separate #RRGGBB colour. Windows contrast themes keep their own outline (upstream #2202).
- Turn an island back on in the same row to restore its position. The AI limits switch remembers the row too, even after a restart (upstream #2199).
- Choose Background for song progress to tint the played part of the pill, or keep the thin line. High contrast uses the line (upstream #2197).
- Keep Smooth below a screenshot tool's full-screen capture on each monitor, even when another monitor has focus (upstream #2198).
- Enable WeChat flash alerts without turning on alerts for every flashing window. Repeated pulses from the tray and window are grouped (upstream #2195).
- Turn on Show message first to put the message above the title and source in the pill and top island (upstream #2195).
- Use the down arrow in the taskbar pill to read a saved notification in full without opening the sending app.

## 0.6.41

### Nice Smooth

- Choose Double-click to launch apps in Apps and windows. A single click still switches between open windows. Pen and touch keep their usual tap behavior (upstream #2182).
- Turn off the background behind the app icon under the pointer without losing magnification, click feedback or keyboard focus (upstream #2184).
- After sleep, the bar restores the position and scale of visible islands, app icons and running marks instead of leaving them squeezed (upstream #1307, #1928, #2181).
- When Smooth regains the tray from Explorer, it asks apps to refresh existing icons and tooltips too. You can also use Refresh in the tray panel (upstream #2193).
- Desktop apps and shortcuts launched through Explorer pick up changes to Windows environment variables without restarting Smooth (upstream #2190).
- Brightness notifications now follow the desktop process even when Smooth replaces the Windows taskbar (upstream #2131).
- The pill can report brightness keys even without a visible flyout and recognizes the older Windows brightness indicator (upstream #2131).
- Ignore malformed tray messages and invalid callbacks instead of crashing or sending a click to the wrong handler (upstream #2192).
- Stop searching for taskbars if Explorer keeps rearranging the same windows, avoiding a hang during display changes (upstream #2192).
- Canceled or postponed actions no longer run at their old time when several timers expire together (upstream #2192).
- Reject incomplete HTTPS addresses before fetching a calendar, feed or update (upstream #2192).

## 0.6.40

### Nice Smooth

- Set one to six focus rounds in Home. The timer keeps track of rounds through breaks, pauses, extensions and restarts (upstream #2170).
- Right-click an app or a notification to mute its notifications, or mute it while reading the full message (upstream #2172).
- Muting an app now covers its tray balloons even when Windows uses a different identifier for its notifications (upstream #2172).
- When several sets of timed lyrics fit the recording, Smooth prefers the writing system of your interface language (upstream #2097).
- If a joint artist credit finds no matching lyrics, Smooth tries the first artist as well (upstream #2097).
- The screenshot preview stays open when you hold the pointer over the pill while it resizes (upstream #2179).
- Choose Centered on the bar for Start. Floating Home also centers when opened from the middle pill (upstream #2175).
- Control apps playing through an output other than the Windows default in the volume mixer (upstream #2178).
- Store apps that play audio through a helper process now share a volume and mute control with that helper (upstream #2178).
- Phone Link shows the original app name when available. An empty mirror of a desktop message no longer interrupts the full notification (upstream #2180).
- Corner notifications skip empty or repeated headings, center single lines and leave room for actions such as Join and Five more minutes (upstream #2180).

## 0.6.39

### Nice Smooth

- Keep selected islands visible when the bar hides. Choose Apps to leave the middle in place while the sides disappear. Full-screen apps still get the whole screen (upstream #2166).
- The music pill keeps its playback buttons at the same distance from the right edge, even for short titles (upstream #2168).
- Add Progress to the bar to follow downloads, copies and other tasks that report progress to the replacement taskbar. Click a task to return to its window (upstream #2164).
- The top notification island can now stack up to three messages. Expand or dismiss each one separately (upstream #2127).
- Open the full text of a long notification directly from a corner card (upstream #2127).
- Identical text from different apps or websites no longer makes one notification disappear as a duplicate (upstream #2165).
- A slow response from Explorer during a screen-sharing check no longer holds up the bar for seconds (upstream #2157).
- Open Windows clipboard history from Smooth’s Win+V panel without switching off the shortcut. The two histories stay separate (upstream #2169).
- Choose when the evening greeting begins, from 16:00 to 19:00, for both Home and the pill (upstream #2151).
- Ctrl+Shift+click an app or press Win+Ctrl+Shift+1–9 to request an administrator launch through Windows (upstream #2128).

## 0.6.38

### Nice Smooth

- Adjust Preview size from 50% to 300% in Apps and windows. The grid adapts to the screen and keeps every window reachable (upstream #2159).
- While dragging a file, pause over a preview arrow to turn one page. Move off and back to turn another, or hold over a window to bring it forward (upstream #2150).
- Turn on Only the hovered icon to enlarge one icon from its center without moving the neighboring buttons (upstream #2160).
- Clear everything stays at the top of the notification list. Expand all senders together, collapse them to the newest message each, or open individual groups (upstream #2156).
- Add the window switcher to the bar to choose a window with the mouse without holding Alt (upstream #2079).
- Keep playback buttons visible beside lyrics and the waveform in the full music pill, even when the pointer is elsewhere (upstream #2146).
- Right-click an app to see task headings and local shortcut icons in its jump list (upstream #2149).
- Point at a file in a jump list to check its path before opening. Paths stay hidden on private screens (upstream #2149).
- App badges follow Windows by default. Turn off that link to show badges in Smooth independently (upstream #2148).
- If you move the running portable copy and the original file is gone, installation and Start with Windows now ask Windows for its current location (upstream #2142, #2152).

## 0.6.37

### Nice Smooth

- Turn on Recently used apps in Start and search for a row above recent files. It skips open apps, visible pins and hidden apps, and stays off private screens (upstream #1118, #2092).
- Missing taskbar icons get another chance to load after startup. Retries stop after four attempts or as soon as the icon appears (upstream #2141).
- Apps that report their identity late can rejoin the right taskbar pin, including separate shortcuts for different accounts (upstream #2137).
- Alt+Tab now animates the selection inside the new tile without slipping behind live window previews (upstream #2139).
- Enable Gemini in AI limits to read the selected Antigravity Tools account's local quota cache. Off by default (upstream #2024, #2116).
- Turn off Music waveform in Islands to keep the controls and lyrics without listening for audio levels (upstream #2136).
- Paused music stops scrolling, and tiny fluctuations in steady audio no longer restart the bar animations (upstream #2136).
- The pill centers the current lyric. Title and artist return during breaks (upstream #2097).
- Lyric lookup now recognizes quoted soundtrack credits without dropping ordinary titles starting with From (upstream #2097).
- Chinese interfaces display lyrics in simplified or traditional characters using Windows locally. Timing stays unchanged (upstream #2102).

## 0.6.36

### Nice Smooth

- Separate pinned and running apps in Apps settings to keep pins first. Running a pinned app does not add a second icon (upstream #2124).
- Choose a specific display for notifications. When it disconnects, alerts stay off other screens (upstream #2127).
- Choose Speed on the disk island to see read and write speeds. Open the panel to compare individual drives (upstream #2106).
- Mapped network drives now appear alongside local disks. Free space loads separately so a slow share does not hold up the other readings (upstream #2106).
- The tray arrow and overflow count respond all the way to the edge of their island. You can still drag beside pinned icons (upstream #2132).
- Click an empty spot in the standalone player to collapse it. A drag or a near miss on a button leaves it open (upstream #2129).
- Small changes now shows Scroll Lock and Insert. Shift+Insert and Ctrl+Insert do not trigger a message (upstream #2120).
- Apple Music lyrics highlight one second earlier to compensate for whole-second position updates. Seeking still uses the original time (upstream #2093).
- Start checks initials as you type without building a full set for every name (upstream #2126).
- Bar animations stop asking for updates once they settle or are replaced (upstream #2123).

## 0.6.35

### Nice Smooth

- Window previews now fit the visible shape of each window, leaving less empty space around tall windows (upstream #2105).
- More apps uses a compact five-column grid with your chosen icon size. Point at an icon for its name (upstream #2115).
- Hover over an app in More apps to see and manage its windows without closing the grid. Escape closes the previews first (upstream #2110).
- Refresh AI limits from the panel even without Magpie. Manual refresh skips the web cache, and the panel shows when it is busy (upstream #2117).
- Custom AI sources can supply a numeric balance and a three-letter unit such as USD. Daily spending accepts the same unit (upstream #2112).
- Full memory meters put the percentage above the amount used, beside the ring (upstream #2107).
- The full network meter stacks upload and download speeds beside a graph of recent traffic (upstream #2108).
- Tray icons recover their picture after an unfinished blink or a brief removal and return, as can happen in WeChat and WeCom (upstream #2104, #2113).
- With new song alerts on, seeking through a recording no longer announces a brief pause and resume (upstream #2118).
- A warning from the app in front no longer makes its icon bounce or asks for your attention in the pill. Other windows can still show their own attention mark (upstream #2067, #2103).

## 0.6.34

### Nice Smooth

- Short top-island notifications and live Magpie labels now fit their text instead of leaving a wide gap on the right.
- Under Notifications → Local AI sessions, choose When needed or Also when done. Agent alerts appear at the top without moving your other notifications. Off by default (upstream #2095).
- Open AI limits to see local sessions alongside your accounts. Questions and permission requests come first. Select a session with a verified window to switch to it; approvals stay in the original app (upstream #2095).
- Connect Claude Code, Codex or a custom tool through --agent-event. The built-in hook adapters leave out prompts, replies and tool arguments. See Local AI sessions in the README for setup (upstream #2095).
- Bluetooth battery rings now change colour with charge. With device batteries and battery alerts enabled, a low device is named once per charge, even if it reconnects (upstream #2094).
- Turn on Open Quick settings on hover under Quick settings to use the network, volume or battery icons without clicking (upstream #2096).
- Screenshot tools stay open while you read a button's tooltip (upstream #2096).
- Pinned Windows shortcuts keep their launch arguments when opening a window or dropping a file onto them (upstream #2074).
- Shortcuts dragged onto the bar keep their app grouping after restarting Smooth (upstream #2074).
- Apps sharing a host can show their distinct shortcut and window icons. Your own chosen icon still takes priority (upstream #2074).

## 0.6.33

### Nice Smooth

- Under Islands, turn on Compact language code to put the current language in the accent colour next to the clock. The keyboard menu still distinguishes layouts such as UK and US (upstream #2091).
- Single-line dates and times now share a baseline, size and weight. The date stays dimmer, even when it comes last (upstream #2091).
- Start groups Chinese app names by Pinyin, Japanese kana by row and Korean names by initial consonant. The jump list uses the same order (upstream #2090).
- Find Chinese apps in Start by typing Pinyin or initials. Both weixin and wx find 微信 (upstream #2090).
- Under Notifications, turn on Highlight the sending app to outline its button while the notification is visible. If the button is tucked away, look for the outline on More (upstream #2083).
- Appearance → Always show scrollbars keeps the handle visible when there is more to scroll. The calendar agenda has its own draggable handle (upstream #913).
- Drag the playback position and release to seek. If the player or track changes mid-drag, the new track keeps its place (upstream #2075).
- Apple Music track matching now ignores album names appended to the artist, without changing the text on screen (upstream #2077).
- Bluetooth devices paired through multiple adapters no longer keep showing a stale connection or battery level. Different devices with the same name stay separate (upstream #2081).
- When the Bluetooth tray icon misses startup, Smooth asks its window again even if the volume icon has already appeared (upstream #2072).
- On Windows 10 the desktop indicator follows the current sign-in session instead of staying on the first desktop (upstream #2073).

## 0.6.32

### Nice Smooth

- Dragging a file to the bottom edge now checks for a Windows taskbar that has slid back over Smooth, including after the reveal animation (upstream #2058).
- Window previews can appear under a stationary pointer when an app gains a window or a menu stops blocking the preview (upstream #2026).
- A keyboard selection in Alt+Tab stays on the chosen window when search results or clipboard history refresh, or the cards move under a still pointer (upstream #2060).
- Checking for exclusive games no longer holds up auto-hide while Windows responds, especially when starting video playback (upstream #2059).
- Visible main windows without titles, such as Digilink Neo, can appear on the bar and in search under their app names (upstream #2054).
- Under Privacy → Clipboard exclusions, choose programs whose copies Smooth should leave alone. The list uses .exe names, not installation paths. Illustrator remains excluded (upstream #2023).
- A warning dialog belonging to the foreground window no longer makes the pill ask for your attention. Other windows can still alert you (upstream #2067).
- Start ignores an old loss of focus after the Win key has already brought it back, and keeps the search box ready for typing (upstream #2068).
- If Windows takes over Alt+Tab, Smooth steps aside instead of showing a second switcher or switching again when you release Alt (upstream #2070 and #1940).
- Live glass no longer needs a visible sample point above the bar, reducing the small bright dot on dark backgrounds (upstream #1961).
- The “When maximised” bar background ignores hidden and transparent windows and those behind the desktop after Win+D (upstream #1992).

## 0.6.31

### Nice Smooth

- Choose Settings → Notifications → Show new ones → Top island to show messages at the top centre without moving the bar. Try Preview, point to keep a message open or use the down arrow to read a saved message in full. Nothing stays at the top between messages.
- Single-character input indicators such as 中 and 英 sit in the centre of their space. Switching scripts keeps the clock in place (upstream #1739).
- The input indicator responds sooner to Ctrl and Shift on keyboards that use them to switch scripts, without more background polling (upstream #1739).
- A notification in the bar's pill now waits while you point at it, just like a separate notification card (upstream #1705).
- Panels opened by hovering stay open while you use a menu or drag a slider outside the panel (upstream #1675).
- AI limits from multiple readings use the latest value for each period. A weekly update no longer drops a session with a known reset still ahead. Custom sources can give each window its own reading time (upstream #1662).
- The mixer, mute button and volume wheel recognise the same program even if Windows changes the capitalisation of its path (upstream #1674).
- If an external monitor rejects a brightness change, Smooth keeps the brightness it read instead of reporting the requested value (upstream #1700).
- Repeated app visibility, muted sender and tray icon entries in settings are removed without changing the order of the remaining entries (upstream #1708).
- Search understands percentages such as 80 的 15%, 15% de 80, 15% von 80 and 15% di 80 (upstream #1678).

## 0.6.30

### Nice Smooth

- Add Task View beside your apps. Click to open Windows Task View, or right-click for the desktop menu. Existing layouts keep their order. Turn it on under Islands (upstream #2047).
- When Start or Search takes the place of the pill, the search box shows volume, mute and brightness changes (upstream #2048).
- Weather icons no longer depend on emoji fonts. Fog is visible on Windows 11, and partly cloudy nights show a moon (upstream #2049).
- Pin a preferred music app in Home or the player. While it plays, it takes priority over other apps. The dots still let you switch temporarily (upstream #2050).
- Select CMA, ECMWF or GFS under Weather and accounts. Open-Meteo fills gaps such as missing rain chances with its automatic forecast. Automatic remains the default (upstream #2051).
- Under Bar, set how long to wait before hiding or showing at the screen edge. Each display can use its own delays. Dragging a file, tapping or clicking still calls the bar promptly (upstream #1905).
- Show live text beside a pinned tray icon. Choose the letters button under Tray icons or use Shift + right-click. On a crowded or private display the icon can stand alone (upstream #1891).
- Custom AI quota files can give each account an id. Renaming an account keeps its visibility setting, and accounts with the same name can stay separate (upstream #1703).
- When a custom HTTPS quota request fails, Smooth can try again on the next refresh instead of caching the error for five minutes (upstream #1679).
- On streams and podcasts with a non-zero start time, the playback position and seeking now use the same starting point (upstream #1676).
- In Home and the music player, grab the progress bar anywhere between the track details and the playback controls (upstream #1717).
- The Wi-Fi list no longer leaves a blank password row after a network disappears during a scan (upstream #1707).

## 0.6.29

### Nice Smooth

- If Smooth cannot back up a damaged data file, it keeps the original instead of overwriting it. The next save tries the backup again (upstream #2037).
- Restoring microphones or leaving airplane mode no longer turns on unrelated devices when the ones Smooth changed were unplugged or restored by hand (upstream #2038).
- Clipboard history releases the Windows clipboard before decoding text and bitmaps, so other programs can paste sooner (upstream #2036).
- A delayed repeat of an earlier screenshot no longer interrupts the offer for your latest capture (upstream #2039).
- Pasting text with Unicode line or paragraph breaks into a single-line field now leaves spaces between words (upstream #2044).
- If one Codex quota is missing its percentage, AI limits still shows the other valid reading (upstream #2041).
- T3 Code can alert you when another run in the same thread needs an answer or approval, even if the last run was waiting too (upstream #2040).
- Calendar events lasting exactly 24 hours now end at the right time across daylight saving changes. A calendar day still ends at the same local hour (upstream #2042).
- Quick add recognises a.m. and p.m. before punctuation. “Dentist tomorrow at 5 a.m.!” stays in the morning (upstream #2043).
- In Start, type кило to find Kilo or kilo to find Кило. Direct matches appear first. This applies to app names, not system commands (upstream #1920).

## 0.6.28

### Nice Smooth

- In the All apps grid, choose Recent to put the apps you just used first. Choose By name to clear that order. Private screens always use names (upstream #2025).
- Turn on Show “Copied” in the pill under Privacy for a confirmation without the copied content. Click it to open clipboard history (upstream #1997).
- Turn on Reserve room for the pill under Islands to reduce movement when music or alerts appear. It uses only spare room after fitting your apps (upstream #2002).
- On a top bar, app badges sit at the bottom right of each icon, away from the screen edge and progress marks (upstream #2035).
- The music pill picks up a soft tint from the album cover. Turn off Colour from the album cover in Appearance to use the ordinary colours (upstream #1872).
- Cycle accent colour in Appearance changes the accent every minute. Switching it off restores your previous choice (upstream #1865).
- When Everything is enabled, Start accepts its wildcards, paths, filters and regular expressions. Try ext:pdf report or *.png | *.jpg (upstream #1921).
- Choose how Everything sorts file results by name, path, size, run count or one of four dates. The file order survives refreshes of the app list (upstream #1921).
- Hide the Free up space button under Islands → Disks if you only use the panel to check or open drives (upstream #2020).
- Scroll the drive list on short screens. The heading and shortcuts stay within reach even with many drives connected (upstream #2020).

## 0.6.27

### Nice Smooth

- Dragging a file across app icons or the Recycle Bin no longer crashes Smooth and brings back the Windows taskbar when the drop hint changes.
- Window previews can appear when you move straight from a screenshot popup to an app, or leave a settings button focused. Active text fields still keep the keyboard (upstream #2026).
- Adjust App icon spacing in Settings → Apps and windows from 38 to 62 px without changing icon size. The default is still 42 px (upstream #2013, #2018).
- The resting dot now lines up with the other islands. Floating panels stay in place when it wakes up (upstream #2002, #2027).
- Scroll the Memory panel to see programs beyond the first six. The usage gauge stays in view (upstream #2017).
- Drop a pinned tray icon on the centre of a background icon to swap them. Drop at the edge to unpin as before (upstream #2011).
- Press Win+X, then U, then the letter next to a power command. Holding U down won't select Shut down (upstream #2009).
- Alt+Tab now rechecks the Alt key when a keyboard utility such as PowerToys delays sending it (upstream #149, #1954).
- Search and the timer understand Thai, Bengali and Hindi time units and local digits (upstream #1970).
- A paused preview without an artist or track controls can give way to your music. Choosing a player yourself still takes priority (upstream #1222).
- To avoid interrupting copy and paste in Adobe Illustrator, Smooth leaves its clipboard contents out of history. History stays on for other programs (upstream #2023).

## 0.6.26

### Nice Smooth

- Drop a resizable window's preview at the left or right edge of a screen to take half the work area. The outline shows where it will land (upstream #1893).
- Press Win+Alt+1 through 9 to open an app's menu and jump list in main bar order (upstream #1897).
- Choosing a window with Alt+Tab or the bar skips unavailable popups and helps keep the chosen window in front (upstream #1994).
- Maximized windows no longer jitter when Smooth repeatedly reopens an auto-hidden Windows taskbar alongside another desktop bar (upstream #2000).
- Drop an overflow tray icon on the centre of a visible icon to swap them. Drop between icons to insert instead (upstream #2005).
- Tray icons can now appear when an app sends its picture and click handling in separate updates (upstream #1996).
- Use Refresh in Settings → Islands → Tray icons to retry missing icons without restarting Smooth (upstream #1996).
- Click the month heading in the clock calendar for a year overview. Page Up and Page Down change years, and Esc returns to the original date (upstream #1999).
- When location permissions block Wi-Fi scans, quick settings still offer saved networks and a shortcut to the Windows network list (upstream #1869).
- Start finds shortcuts in nested menu folders faster while keeping their localized names (upstream #1991).

## 0.6.25

### Nice Smooth

- Click a session or weekly AI limit to see how it changed. Point at a reading for its local time or zoom in on the last five hours. History stays in memory unless you turn on Keep limit history (upstream #1934).
- Custom limits can include daily amounts in `days`. The chart shows up to two weeks and distinguishes zero spending from missing days (upstream #1985).
- Compare two weeks of spending by provider in Magpie's Usage and cost view, using the same local report as before.
- Older apps with monochrome icons can show their icons on the bar and in the tray. Empty or incomplete pictures no longer break resizing (upstream #1801).
- Smooth can repaint after Direct2D loses its drawing surface even when Windows reports a healthy graphics device (upstream #1870).
- If displays are not ready at sign-in, Smooth retries and waits for a working bar before taking over from Explorer (upstream #1895).
- Keyboard language names in the pill and menu follow the language of Smooth when Windows can translate them (upstream #1765).
- Win+R respects the default input override for keyboard layouts already loaded in Windows. It leaves input method profiles alone (upstream #1699).
- Show desktop also works without Explorer's taskbar. A second click restores just the windows Smooth minimized on the current desktop (upstream #1752).
- The airplane mode watcher releases its Windows registry handle when it stops (upstream #1761).

## 0.6.24

### Nice Smooth

- With key and token filtering on, clipboard history now checks passwords in connection addresses using the same rules as other passwords. Ordinary links and SSH addresses without a password still work (upstream #1988).
- Paste a GitHub repository, issue or clone address in Settings to follow its owner instead of the repository name (upstream #1987).
- AI limits show tenths of a percent near empty and full. Small amounts no longer look like zero usage or a completely untouched allowance (upstream #1986).
- When several Windows notifications arrive together, the pill or corner card now shows them in turn. Up to six can wait for 30 seconds. Muted and dismissed messages are skipped (upstream #1864).
- Phone Link can alert you to a new message even when it replaces the last one in the same conversation. Ordinary progress updates stay quiet (upstream #1864).
- Notifications can find an app icon even when the shortcut name uses different capitalization. Without an icon, the initial comes from the display name (upstream #1882).
- Under Islands, Show battery changes tells you about plugging in, unplugging, a full or low battery and battery saver. Click the pill reminder to open Power (upstream #1981).
- Smooth also looks for battery readings on paired Bluetooth input devices' HID nodes. A silent headset jack no longer makes a controller appear disconnected (upstream #1973).
- Earbuds that Windows groups as one device share one row in Bluetooth. When both report a charge, the lower reading is shown (upstream #1832).
- When switching out of a borderless game, Smooth hands focus to the chosen window before hiding the switcher so the game is less likely to cover it (upstream #1979).
- The colour picker no longer copies white when Windows cannot read the pixel. File pickers release their Windows resources even on cancellation (upstream #1887).
- Clock times just before midnight wrap to the previous day instead of showing negative minutes (upstream #1852).
- Bracketed labels before links stay intact in the update notes (upstream #1843).

## 0.6.23

### Nice Smooth

- Click to keep window previews open, then use the arrow keys to move between cards, even across pages. Home and End select the first and last window. Tab still reaches the buttons.
- When each window has its own taskbar button, scrolling to switch windows now respects the same oldest-first or newest-first order as grouped previews.
- The volume handles in the music card and mixer follow the pointer all the way to both ends of the track (upstream #1980).
- Open the mixer in Quick settings to keep master volume at the top and see up to six apps before scrolling. The panel shrinks for shorter lists (upstream #1977).
- The music pill leaves out unavailable track buttons. With neither previous nor next, the title gets more room (upstream #1972).
- An app can hop again for a new message after 2.5 seconds without a flash. Continuous flashing still causes only one hop (upstream #1929).
- Choose Compact, Normal or Tall under Home panel to change how much room its lists get. Normal keeps the automatic height (upstream #1917).
- Show everything and Clear everything stay below the Stash list in Home. If only pinned items remain, there is no clear button (upstream #1910).
- Under Islands, the notification bell can now hide when its list is empty. An open list stays in place when you clear it (upstream #1953).
- Smooth ignores empty Windows power messages instead of trying to read missing brightness, display or energy saver values (upstream #1904).

## 0.6.22

### Nice Smooth

- Find missed calendar reminders in Notifications until you dismiss them or exit Smooth. If several are due together, all are listed, with meeting links where available (upstream #1967).
- Reminders no longer depend on when the clock was drawn. Late calendar syncs and newly added events can still trigger a reminder, and a clock change does not repeat one you already saw (upstream #1966).
- Type 00:00 for a midnight appointment or leave out the time for an all-day event. Existing all-day entries keep their meaning (upstream #1966).
- Start a Chinese timer with 计时器 10 or 10分钟倒计时. Traditional Chinese 計時器 works too (upstream #1969).
- Korean appointments now keep the minutes in phrases such as 3시 30분에 and 3시 반에 (upstream #1971).
- Quota reset times from Magpie and custom usage files accept offsets such as +0530 as well as +05:30 (upstream #1964).
- Smooth picks up live edits to config.toml saved as Windows Unicode (UTF-16LE with a byte order mark). A broken encoding leaves current settings in place without repeated reads (upstream #1968).
- Compact and number-only meters keep measuring when consecutive readings look the same (upstream #1975).
- An open meter panel stops sampling while the screen is off or the session is locked (upstream #1962).
- The CPU panel takes a second reading after a quarter of a second instead of initially ranking programs by memory (upstream #1963).
- A flashing background window without a taskbar icon no longer makes Smooth repaint the app row (upstream #1974).

## 0.6.21

### Nice Smooth

- A window preview keeps its proportions if you resize it while another preview is still loading.
- Choose which open apps each screen shows. Automatic follows the global setting, and you can override it with All or Only its own (upstream #1951).
- Give the hidden bar a brief glow when an app opens or asks for attention. Choose 1, 2, 3 or 5 seconds. Off by default (upstream #1947).
- Invisible and heavily cropped windows no longer make the bar hide as if a full-screen app had opened (upstream #1930).
- When the bar hides, notifications move into the corner with your chosen margin and stay clear of a clock or pill that remains visible (upstream #1957).
- Choose Only the cover for music. Point at it for the title, playback controls and optional lyrics (upstream #1950).
- Move individual Quick settings tiles between the wide and small rows and arrange them in the order you want (upstream #1958).
- Scroll through crowded tray icons in Quick settings or behind the arrow. The last rows no longer overlap on short screens (upstream #1960).
- Smooth can recover a second tray icon from an app even if its first icon is already visible (upstream #1960).
- Start favours apps you have used more over the last two weeks when several match your search equally well (upstream #1943).
- Find supported Windows apps by their English names even on a system in another language (upstream #1946).

## 0.6.20

### Nice Smooth

- Minimize a window right from its taskbar preview without bringing it forward. The button disappears once the window is minimized (upstream #1896).
- In the Win+X menu, press the letter shown next to a command to run it. U only opens the power menu, even if you hold it down (upstream #1879).
- Tray icons in Quick settings and In the background now give apps time to open their own menus on a single click or right-click. You can still double-click (upstream #1849).
- Solid glass follows the Windows ClearType setting. Transparent backgrounds keep grayscale smoothing (upstream #1932).
- Hide Windows notification banners now catches more pop-ups that used to slip through. Find the switch next to the notification position setting (upstream #1936).
- Disk space keeps its place when the bar returns. A dash means there is no reading yet, not that the disk is full (upstream #1938).
- Right-click an app in Start to rename it. Both the new name and the original still work in search (upstream #1935).
- Hide duplicate entries in All apps without uninstalling anything. Restore them from Hidden in Start (upstream #1935).
- Change or reset an app's icon in Start. The taskbar uses the same icon (upstream #1935).
- Open Windows shortcut properties from Start when Smooth can identify the exact shortcut, without changing the program itself (upstream #1935).

## 0.6.19

### Nice Smooth

- If a window takes a while to open, its missing preview can now appear when Windows reports a change. You can keep hovering, and the other previews stay in place (related to upstream #418).
- See separate marks for multiple windows of an app and hover for the exact count (upstream #1906).
- Choose Two fixed bars to put apps at the bottom and information at the top (upstream #1885).
- After waking up, Smooth checks that the bar and its click targets are still in the right place, even if the screen changed resolution only briefly (upstream #1928).
- Organise pinned apps in Start into named groups. Drag between groups or remove a group without losing its apps or folders (upstream #1845).
- Choose small, standard or large icons in Start without changing the grid (upstream #1927).
- Right-click a bar component and choose Configure to jump to its highlighted setting (upstream #1927).
- Use a pen to hover, tap or right-click with the barrel button. An interrupted stroke no longer leaves the bar pressed (upstream #1912).
- Hide previews on this screen now also hides clipboard entries, screenshots, notifications and verification codes in Smooth (upstream #1781).
- Smooth can start while Windows looks up your display name, even if a domain server is unreachable. Start no longer waits for the account picture either (related to upstream #1923).

## 0.6.18

### Nice Smooth

- Clicking a window preview still works if its title changes mid-click. If another window or control takes its place, the click is cancelled.
- When Windows declines to bring an app forward, Smooth tries again if you have not already switched windows. Hidden dialogs no longer take the place of the main window (related to upstream #1844).
- Save named presets in Quick Settings → Sound. Choose an output, optionally set a volume and mute microphones. Disconnected outputs stay unavailable until reconnected, and presets never unmute a microphone (upstream #1782).
- Turn on Reveal the bar in full screen and pause at the screen edge for 400 ms to reach the bar without leaving a video. Games are excluded (upstream #1890).
- Use Follow the active window to keep a single bar on the screen where you are working (upstream #1833).
- Keep the pill centred while its neighbours stay attached. When there is not enough room, the whole group centres instead (upstream #1830).
- Choose Ring overview for the meters to see several readings together. Click through to inspect an individual meter (upstream #1854).
- The glass behind magnified app icons now grows with them and moves nearby islands aside without moving the preview targets (upstream #1804).
- Pick a colour for each subscribed calendar, including existing subscriptions. The month and day views use the same colours (upstream #1807).
- Panels ease back into the pill or fade away more smoothly, including when you reopen one before it finishes closing (upstream #1880).

## 0.6.17

### Nice Smooth

- When Windows loses a live thumbnail, Smooth asks for that picture again without blinking the previews beside it (upstream #418).
- Paused music and apps with several windows no longer cover minimized window previews with the same album art (upstream #1685).
- Drag Settings to another display, even one with a different scale (upstream #1829).
- Keep Settings open while you use Start, the bar or window previews to check your changes (upstream #1834, #1838).
- In Quick Settings → Bluetooth, choose Forget and confirm to remove a paired device (upstream #1839).
- Turn off Show the pill to hide it. Notifications then appear in a corner (upstream #1881).
- In Settings → Islands, enable Memory and choose Show memory only on alert. It appears after 10 seconds above 85% and hides after 30 seconds below 75%, once you finish reading it (upstream #1780).
- The Start icon keeps spinning around its center when you change its size or artwork (upstream #1856).
- On laptops in discrete graphics mode, Smooth can now find the brightness slider for a built-in display reported as external when Windows identifies its backlight (upstream #1802).
- Pins keep their app ID when Windows supplies no shortcut path. Smooth also repairs capitalization changes when there is only one match, keeping browser profiles separate (related to upstream #1868).

## 0.6.16

### Nice Smooth

- If another app slides under a stationary pointer, its window previews now follow it. Dragging a preview also checks that the window under your finger has not changed.
- Resizing a window while its preview is open updates the picture to fit, without blinking the other pictures.
- Start finds common Windows settings such as Clipboard and Game Mode. For more, turn on Index Windows settings in Settings → Start and search. The local list loads in the background when Start opens (upstream #1805).
- In the Win+X menu, pause over Shut down or sign out to open the power submenu alongside it (upstream #1824).
- Restart respects the Windows sign-in preference for reopening restartable apps (upstream #1857).
- A tray icon changing its tooltip no longer cancels a click. Double clicks follow the icon, not its position in the list (upstream #1849).
- In the standalone music player, use the Home button to get to notifications, Stash and the rest of Home without stopping playback (upstream #1840).
- In Settings → Home panel, turn off Greeting to keep just the date and time in the header (upstream #1853).
- For separate meters, choose Icons in Settings → Islands → Meters. Point at an icon for the reading or click for details (upstream #1853).
- Balance-only AI limits have equal padding on both sides, including at high display scales (upstream #1778).

## 0.6.15

### Nice Smooth

- Presenting on a second screen? In Quick settings, turn on Hide previews on this screen to hide window pictures, titles and recent Start files there. Mirrored displays share the privacy setting (upstream #1781).
- Settings returns to your page and scroll position after you choose a file, cancel the picker or change displays (upstream #1768).
- Start can expand from the apps bar, and Calendar opens by the clock you clicked, including on other screens (upstream #1775).
- In Settings → Islands, show A or a next to the language to check Caps Lock while typing in English (upstream #1763).
- The input indicator can briefly tell you when you switch between Chinese and English inside the same input method (upstream #1770).
- Choose an output in Settings → Islands → Offer to switch back. When Windows switches to it, click the pill to return to the previous output if it is still connected (upstream #1788).
- Show music only when it starts, resumes or changes tracks. The pill clears on pause or after the notification timeout. You can also click it to bring the playing app to the front (upstream #1791).
- In Settings → Islands, match the height of the resting and music pill to the other islands. Notifications still expand to show their text (upstream #1776).
- With the bar always visible, space reserved and its background off, turn on Flush with maximised windows to remove the gap above or below them (upstream #1831).
- Add Touch keyboard in Settings → Islands to open the Windows touch keyboard directly from the bar (upstream #1825).

## 0.6.14

### Nice Smooth

- When you scroll over an app to adjust its volume, the percentage floats above the icon or its window previews. The app stays under the pointer (upstream #1767).
- With separate windows and titles on the bar, each title moves with its icon when another window closes (upstream #1756).
- Live calls with changing titles update in place. The pill no longer fades or changes width every time a call timer advances (upstream #1757).
- In Settings → Islands, add Microphone to see the Windows mute state on each screen. Click to mute or restore microphones, and optionally show the status in words (upstream #1769).
- Keep Show desktop clickable but invisible until you point at it or focus it with the keyboard. Turn this on in Settings → Islands (upstream #1762).
- In Settings → Bar, move the middle group next to the left or right group without rearranging its islands (upstream #1755).
- Turning on the background no longer nudges the bar away from the screen edge. You can set a separate edge distance for the background in Settings → Bar (upstream #1748).
- Quick settings also finds personal Windows VPN connections missing from the usual list and lets you connect or disconnect them (upstream #1745).
- Resource totals and End task now keep terminal workloads and independently installed programs separate from the launcher that started them (upstream #1744).
- When Smooth runs as administrator, it asks the Windows desktop to launch ordinary apps with your usual permissions. Run as administrator remains available (upstream #1350).

## 0.6.13

### Nice Smooth

- In Settings → Islands, place the Recycle Bin beside Show desktop or keep it by your apps. Point to it to see the item count and total size (upstream #1736).
- The Middle and Windows layouts remember their own island positions between restarts. Switching layouts keeps hidden islands hidden (upstream #1727).
- Scroll through all Start search results, or use the arrow keys and Page Up or Page Down. Start can learn from choices beyond the first seven results (upstream #1742).
- Start recognizes web addresses ending in 30 more country domains instead of treating them as search terms (upstream #1691).
- Choose Read QR code on a screenshot or right-click an image in Win+V to find it. Smooth reads the code locally and waits for you to copy the text or open a web link (upstream #1719).
- Choose between Windows input methods that share the same language and keyboard layout. The menu marks the active one (upstream #1720).
- Click a gap between Alt+Tab previews to cancel without switching windows (upstream #1715).
- Smooth can recover tray icons registered with Explorer before Smooth saw them and retry icons that were not ready at startup (upstream #1680 and #1587).
- Slow uploads and downloads now show smaller units and more precision instead of both rounding to zero (upstream #1692).
- Saving a Word document in Downloads no longer triggers a download notification (upstream #1687).

## 0.6.12

### Nice Smooth

- Turn the wheel over window previews and keep the pointer still. Peek and the full title now follow the new window under the pointer.
- When windows change order, keyboard focus stays on the same window and action or clears if it disappears. Identical titles no longer risk closing the wrong window.
- Click the app to keep its hover preview open on the page you're reading. If the last page empties, the picker stays on the previous page even when more windows open.
- In a preview opened by clicking, use Page Up and Page Down to change pages, or Home and End to jump to the first and last pages.
- Missing thumbnails get three more chances to load while the other windows stay visible. If Windows still refuses, the app icon remains.
- Closing or reordering windows no longer leaves a picture under the wrong title during a transition.
- Pages in an open, stationary preview now show their pictures without waiting through another opening animation (upstream #1614).
- In Quick settings → Bluetooth, choose Refresh to update paired devices, connections and available battery levels without leaving the panel. Use Devices to pair a new one (upstream #399).
- Clicking a pinned WeChat or Weixin icon with no open windows now asks the existing tray instance to reopen when exactly one icon matches the installed program (upstream #1333).
- The CPU panel no longer reports spikes when process counters advance before the Windows system clock.

## 0.6.11

### Nice Smooth

- Reuse the last six countdown lengths from the clock beside the timer. Clear them there or switch off history in Home settings (#140).
- Turn on **Pause timers on exit** to resume manually after closing Smooth or restarting Windows. Stopwatches retain elapsed time even after a reboot (#140).
- Choose a WAV file and preview it for up to three seconds under **Ring when the time is up**. If the file goes missing, the Windows alarm plays instead (#140).
- Restart a timer or reset a stopwatch without changing whether it is paused. Paused focus sessions no longer say that alerts are quiet.
- Typing a duration now gives you one play button. It waits until you finish composing text, and the stopwatch no longer overlaps the input.
- Use the arrow next to brightness in Quick settings to adjust each supported display by name. Individual sliders stay independent even when the main slider controls all screens (#1514).
- Brightness keys update the built-in panel immediately without waiting for external displays or interrupting a drag (#1293).
- See the Windows energy saver state separately from power mode. Open its Windows settings from Power. In Quick settings, click the battery for Power or right-click it for Windows power settings (#1421, #212, #1029).
- Choose **All** for the graphics card island to see load, video memory and temperature together. Unavailable readings are omitted (#1514, #921).
- Turn on **Track data usage** for the network island to see downloads and uploads today, this week and this month. Totals cover the selected connection while monitoring, stay on this PC and clear when tracking is switched off (#364).

## 0.6.10

### Nice Smooth

- When an app has too many windows for readable previews, use the wheel or the arrows to page through them. Closing the last window on a page takes you back to a valid page.
- Hover over a preview with a shortened title to read the full window name.
- Pin a window above other apps with the pin beside its preview title. Click again to unpin it (#421).
- In Settings → Bar, assign actions to screen corners, including Show desktop, Task view, notifications and switching desktops. Each display can override the defaults. Choose a delay from 300 to 1200 ms (#421, #508, #1655).
- Choose Peek at desktop for a temporary look. Move away from the corner to bring the windows back without minimizing them (#977).
- Enable Ctrl+Win+1–9 in Shortcuts to jump to a numbered virtual desktop. Win+1–9 still opens apps (#1533).
- Optionally wrap around from the last desktop to the first, or the first to the last, using the wheel or hot corners (#1533).
- In Apps and windows → Alt+Tab, choose the current desktop, all desktops or the Windows setting. This does not change which windows appear on the bar (#1324).
- Keep the clock visible while the bar hides. It makes way for alerts and stays out of full-screen apps (#190).
- Set the hidden bar to wait for a click at the screen edge instead of appearing when the mouse passes over it. Touch and file dragging still work (#1629).

## 0.6.9

### Nice Smooth

- Move the clock and date away from Quick settings. The separate clock keeps your time format and click action (#921).
- Add Brightness and turn the wheel over it to adjust a supported display in 5% steps. It respects the all-screens setting (#740).
- Pin Clipboard to open history without Win+V. With recording off, it takes you to Privacy instead (#92).
- Pin Notifications to see the count, read full messages and dismiss them without opening Home (#92).
- Add a To-do island to see outstanding tasks, add one or mark it done (#92).
- Keep previous, play/pause and next buttons on the bar in a separate Music island (#92).
- Choose a compact music pill with cover art and play/pause. Click the cover to expand the player (#1489).
- Let only selected players appear in the pill. Apps that start later stay out until selected (#732).
- Show active time since Smooth started, even across midnight, without changing daily history (#1384).
- Hide app icons in the screen time island while keeping the breakdown in its panel (#1384).
- In Settings → Islands, select an island and move it left or right within its area. A linked Show desktop button follows Apps (#1555, #1636).
- Choose Baidu, Sogou or 360 Search for Start web searches alongside the existing providers and custom URLs (#1652).
- Reuse unchanged tray pictures on updates and reorders instead of recreating every bitmap. A theme change still refreshes their contrast (#972).

## 0.6.8

### Nice Smooth

- Point at an individual window icon to preview just that window. Preview delay also works for separate icons. Groups fit more comfortably on narrow screens, and a missing Windows thumbnail falls back to the app icon.
- Try window counts, combined system meters, a Bluetooth battery island, per-island tint and corners, or a different size and layout for each screen. The typeface list now previews each font.
- Add up to four programs or folders to Quick settings. Try the playful idle pill. Games reduce motion, and flashing tray icons can reveal a hidden bar.
- Fold AI accounts by source. With general limit alerts off, choose individual recovery alerts. Magpie can suggest an account with more headroom, show the active model, provider, elapsed time and today's average speed in the pill, and report tokens and cost by provider for today, this week or this month.
- In AI settings, choose a Magpie group for Codex or Claude Code, or change the policy of a custom group. Changes require confirmation.
- Update checks now follow Nice Smooth releases instead of upstream Smooth.

## 0.6.7

### Nice Smooth

- In Settings → Appearance → Typeface, search installed Windows text fonts using their local or English names. The menu shows the number of families found. Use the refresh button after installing a font, without leaving the menu.
- Type to filter, use ↑ and ↓ to choose and Enter to apply. Esc clears the query first. The settings search stays separate.

## 0.6.6

### Nice Smooth

- When you hide the bar automatically, turn on **Reveal the bar for alerts** to see flashing windows on their own screen. Muted apps, Do not disturb, focus sessions and full-screen games stay quiet. This listens for window attention, not a tray icon changing on its own (upstream #1628).
- Start search understands “Windows recovery” and “Windows restore point”, as well as the shorter names (#1626).
- Choose a graphics card for its island instead of following the busiest card. If that model is disconnected, Smooth chooses automatically. GPU temperature follows the weather unit on the bar and in the panel (#1624, #1625).
- Swap the date and time in one or two lines (#921). Add **Project display** and **On-screen keyboard** in Quick settings for the Windows projection menu and keyboard (#1520, #1524).
- Under **AI limits → How much to show**, choose **Icons** for compact service icons or **Balance** for amounts only. Choose which accounts belong on the bar; the panel still shows their limits. Custom JSON sources accept a formatted `"balance": "¥28.00"` with or without windows, and `"group": "Work"` to put accounts together under one service for sorting and default bar placement (#1111, #951, part of #90).
- Existing Nice Smooth preview and wheel switches carry over to the new app settings. The custom theme, shadow slider, preview order, desktop button by apps, full notifications and Magpie integration remain available.

### Integrated from upstream Smooth

- Reorder tray icons by dragging, hide individual icons, see progress and badges, drop files onto apps, and separate windows or browser profiles.
- Switch virtual desktops, including with the wheel. Try the new Alt+Tab controls, touch gestures, borders, fonts and power-saving options.
- See GPU and disk activity, network speeds and busy processes. Open Task Manager from the resource panels. Settings can be reset one page at a time.

## 0.6.5

### Nice Smooth

- In Home → Notifications, click the down arrow below the × to read the full title and message supplied by Windows. Scroll through long messages, copy their text, or use Back or Esc to return to the list. Reading does not dismiss the notification or open its app.
- In Settings → Appearance, choose an accent or enter a custom #RRGGBB colour. Theme colour strength extends it to the bar, panels and controls in light and dark themes. At 0% the original look is unchanged. Glass opacity is independent.

## 0.6.4

### Nice Smooth

- Turn on Magpie under Settings → AI limits to see cached quotas and balances from the Magpie app running on this PC. No provider sign-in is needed. Failed readings are skipped rather than shown as empty accounts.
- Open AI limits on the bar to see which provider last served a request. Use the link button to toggle Magpie’s quick panel, or refresh to reread its local cache without polling providers.
- In Settings → AI limits → Provider routing, expand the list to inspect Magpie’s groups, strategies and provider order. A × marks a skipped provider. Close and reopen the list to reread the rules. Smooth never changes your routing.

## 0.6.3

### Nice Smooth

- Settings → Apps and windows: show previews on hover always, only for multiple windows, or never. Choose a delay from 0 to 1,000 ms. Dragging a file still brings up the windows you can drop it into.
- Prefer a quieter bar? Turn hover off and enable “Click to preview multiple windows”. Click the icon again to dismiss the picker. Single-window clicks and Win+number keep working as before.
- Turn on “Scroll over an app to switch windows” to cycle through that app's windows in opening order, reversed if you chose newest first. A single window is never minimised by scrolling.
- In Alt+Tab, use the wheel over the cards to move the selection. Under Settings → Shortcuts you can also enable close buttons on the cards. The arrow keys now skip the filter field.

## 0.6.2

### Nice Smooth

- Under Settings → Bar, adjust the taskbar shadow. At 0% it disappears; 100% keeps the original look. Panels keep their own shadows.
- Under Settings → Apps and windows, order an app’s window previews by stacking order, oldest first or newest first. Smooth remembers when it first sees each window. For windows already open at startup, it estimates their order from back to front.
- Under Settings → Islands, choose “By apps” for Show desktop to keep it next to the apps even when you change layouts. Drag it elsewhere to place it independently.

## 0.7.0

Not released yet. This is what is in so far; more is on its way.

### New

- The settings have a search field, and what stood on long pages has pages of its own.
- Settings can be kept in a file and loaded from one, under Settings → Privacy. A change you make to `config.toml` yourself is taken over at
  once.
- Smooth can be installed from Settings → General, so that it is in Start and under Installed apps.
- There is a version for PCs with an ARM processor, `smooth-arm64.exe`. It updates itself like the other one.
- Pointing at the preview of a window can show the window whole. Switch it on under Settings → Apps and windows → "Peek at windows".
- Drag a file onto an app and rest there: its window comes forward, or its windows to choose from, so that you can drop the file.
- The pill can show every new song for a moment, also while the bar is hidden. Switch it on under Settings → Home panel → Music.
- Windows that ask to be left out of the taskbar can be shown on the bar and in Alt+Tab, one by one, under Settings → Apps and windows.
- Start finds programs that are only on your desktop, the tools of Windows such as Device Manager and Services, and programs by the name of
  their file, such as `regedit`. What you chose for the same letters before comes first the next time.
- In Start, the right arrow reaches what can be done with a result, such as running it as administrator.
- Dates work when you add an event or a to-do, in every language: "Dentist 5 January", "Trip May 5, 2028", "Zahnarzt am 5. Januar um 15 Uhr".
- The wheel turns the calendar of the home panel, by weeks or by months.
- AI limits: accounts of T3 Code are found when it works in WSL, too, and a click on a notification of the Claude app opens the session it came
  from.
- The bar has a left and a right end now. Drag any island there, also the pill and the clock, or choose its place under Settings → Islands.
  What stays in the middle is still centred.
- A layout "As in Windows" under Settings → Bar puts Start and the apps on the left, and the clock and the rest on the right. "Reset the
  layout" brings the old one back, and "Lock the layout" keeps everything from being dragged by accident.
- With several screens, each one can have a bar or not, hide it by itself or not, and leave out islands. Choose the screen at the top of the
  pages Bar and Islands.
- Choose how far the bar is from the edge of the screen, down to touching it.
- A strip of glass behind the bar, from side to side: always, or only while a window is maximised. Off by default, under Settings → Bar.
- A thin line can show where a hidden bar comes out. It turns amber when a program wants you. Off by default.
- Hibernate is in the power menu and in search, on computers where Windows can do it.
- Hold Shift while you click Restart, and Windows starts into its recovery options.
- Paired headphones and speakers can be connected and disconnected in quick settings. The list says when that is under way and when it did
  not work.
- A new page in the settings, "Quick settings", chooses the tiles and puts them in order.
- New tiles, off until you want them: dark mode of Windows, airplane mode, hotspot, VPN, battery saver, and one that mutes all microphones.
- The night light tile switches night light itself.
- A Wi-Fi network can be forgotten.
- Percentages on the sliders for volume and brightness (off until you switch them on).
- One brightness slider for all screens, for those who want it (off).
- A sound after changing the volume, as in Windows (off).
- The language of the keyboard stands next to the clock as soon as there is more than one, for the window you are typing in. A click lists
  all of them, the wheel goes through them, and Japanese, Chinese and Korean show their input mode. It is under Settings → Islands.
- The pill names the new language for a moment when it changes; this can be switched off.
- Seconds on the clock, the date in three forms or none at all, and the date below the time, all under Settings → Islands.
- Choose which symbols the island with the clock shows: clock, weather, network, sound, battery, microphone and camera.
- Batteries of Bluetooth devices: levels for headphones, mice, keyboards and controllers in the quick settings, and, if you like, up to
  three small rings next to the clock that turn orange and red when a battery runs low.
- Airplane mode has its own symbol in the bar.
- The glow at the edge of the screen that shows when you call a hidden bar with the mouse can be switched off.
- Choose what the pill shows while nothing is going on: a greeting, the date, the weather, words of your own, only a dot, or nothing at all.
  With nothing it leaves the bar and comes back when there is something to say.
- The brightness keys of a laptop show in the pill, like the volume, and the Windows bubble stays away.
- The pill can show Caps Lock, Num Lock and another sound output for a moment (Settings → Islands, off by default).
- Point at the music in the pill and it offers previous, pause and next. Can be switched off (Settings → Islands).
- Choose whether the pill shows music at all, and leave out single players, such as the browser. Such a player also makes way for another
  one that plays.
- The pill can show how far the song is, with a thin line (Settings → Islands, off by default).
- The music card in Home has the volume of the player, and a dot for each player, so that you can go straight to the right one.
- A click on the song in Home brings the browser window forward in which it plays.
- The words of the song in the pill, line by line, and all of them in Home, where a click jumps to a line. They come from lrclib.net, which
  gets title and artist, so this is off until you switch it on (Settings → Islands).
- A click on the music can open just the player, a small panel with its volume, instead of all of Home (Settings → Islands, off by default).
- A finished download waits in the pill: click to open it, show it in its folder or drag it away. Programs are only shown in their folder
  (Settings → Notifications, off by default).
- Drag the pinned apps of Start into the order you like. Drop one on another and they become a folder, which you can name, open and take
  apart again. Ctrl with an arrow moves one from the keyboard, and the menu of an app makes folders too.
- All apps can be shown as a list with letters, if you like with the folders of the Windows menu. "A–Z" takes you to a letter, in the list
  and among the tiles.
- Choose where Start opens: out of the pill, at its button, or in the middle of the screen. It comes in three sizes, and pinned apps, recent
  files and all apps can each be left out.
- Win+X, or a right click on the Start button, opens a menu with the tools of Windows, a terminal, and shutting down.
- "Take over" in the settings brings the pins of the Windows Start menu into Start, once.
- More search engines for the web, and any other one by its address.
- If the program Everything is running, it can find the files, on all disks (off until you switch it on).
- The Start button can show four squares or a picture of your own, or not be there at all.
- A right click on an app on the bar lists what the app offers itself, such as recent folders.
- Count with days in the search: "today + 90" or "24.12. - today".
- Buttons for your documents, downloads and pictures beside the power button of Start (off).
- An app you never use can be hidden from Start. The search still finds it.
- If you prefer them, the Start menu of Windows and its search can stay in use while Smooth does the rest (off).
- Copy the text in a picture: from the card of a screenshot, or from the menu of a picture in the clipboard list. Windows reads it on your
  computer.
- A copied link can be shown as a QR code for your phone, and a copied colour can be copied as rgb or hsl from its menu.
- Forget copied things after a day, a week or a month, and choose how many are remembered: 50, 150 or 500 (Settings → Privacy).
- New notifications can show on a card in a corner of the screen instead of in the pill, and with several screens you choose which one tells
  (Settings → Notifications).
- Smooth can hide the banners of Windows, so that nothing shows twice. Calls, alarms and reminders keep theirs. Off by default.
- Notifications and login codes can also show over a video or a game in full screen. Off by default.
- The pill can say so when a window flashes, for messengers that do nothing else when somebody writes. Off by default.
- A stopwatch, next to the timer in Home.
- A timer can ring when the time is up, and offers five more minutes. Choose which quick timers Home has, and whether a break follows focus.
- Smooth can remind you 5 to 60 minutes before an event. When the event has a video call, the pill has a button to join it.
- A click on the clock can open a calendar of its own, with the whole month and the events of the day (Settings → Islands).
- The weather shows seven days with the chance of rain, the hours of the day you click, the UV index and the next sunrise or sunset. Air
  quality can be switched on.
- Windows in Alt+Tab have a button to close them: point at one and click the ×. Ctrl+W closes the chosen one, like Delete.
- The bar and its panels work with a finger: tap, hold for the menu, push lists with momentum, and drag islands and apps along the bar. The
  keyboard on the screen comes when you tap a field, and the panel makes room for it.
- An island for your virtual desktops, as dots or numbers. Click one to go there, turn the wheel for the next, click the one you are on for
  Task View, or right-click to add or close one. Off by default, under Settings → Islands.
- The mouse wheel over the bar can switch virtual desktops instead of changing the volume, under Settings → Bar.
- Alt+Tab can show only the windows of the screen you are on, choose windows only by click, and open at the bar instead of in the middle.
  All off by default, under Settings → Apps and windows.
- Alt and the key above Tab can go through the windows of the app in front. Off by default, under Settings → Shortcuts.
- Apps on the bar show their badges, such as the number of unread messages, and how far they are with a copy or a download. Can be switched
  off under Settings → Apps and windows.
- Drop files on an app to open them with it. Drop a program or a shortcut between the apps to pin it there. Files held over the button for
  the desktop bring the desktop out.
- Choose what a click on an app with several windows does: go to the next one, as before, or show all of them. Or give every window an icon
  of its own, if you like with its title.
- Every open profile of a browser has an icon of its own, with its picture, and can be pinned.
- Shift and a click on an app opens a new window.
- The wheel over an app can go through its windows, or change how loud that app is (off).
- With "Peek at windows" switched on, pointing at the button for the desktop shows the desktop.
- Choose which apps show their windows while you point at them: all, only those with several windows, or none.
- The apps you used last can stay at the end of the bar, up to five of them (off).
- Under open apps there can be lines instead of dots, or nothing at all.
- Choose how much the icons grow under the pointer, and whether they hop. Square icons, as many games have them, can be rounded off (off).
- Drag the icons of programs in the background from quick settings onto the bar, put them in the order you like, and drag them off again.
- Icons in the background that you never need can be hidden, under Settings → Islands → "Tray icons".
- A small arrow on the bar can open the other icons in the background, instead of quick settings (Settings → Islands, off).
- A slider for the shadows under Settings → Appearance, from as they were down to none at all.
- A slider for the corners, from round to square, and a choice for the border of the glass: off, normal or clearer.
- Animations can be on or off in Smooth, whatever Windows is set to.
- While Windows saves energy, Smooth does too: the glass is made from the wallpaper, movements are calmer, and nothing keeps moving. Can be
  switched to always or never.
- Contrast themes of Windows are followed: their colours, plain backgrounds, and outlines around cards, buttons and fields.
- A window that is minimised goes to its icon on the bar, and comes back out of it.
- The typeface is picked from a list of those installed.
- White is among the accent colours.
- Live glass on Windows 10, from version 2004 on.
- An island for the graphics card, whoever made it: its load with a small curve, its video memory or its temperature. The panel shows the
  model, all three, and which apps use it most. With two cards it shows the one that is busier. (Settings → Islands, off)
- Choose how much memory, processor, graphics card, disks and network show on the bar: everything, a compact form, or only the number.
- Choose which drive the disk island is about, or all of them together.
- Choose which network adapter the network island measures, and see speeds in Mbps instead of MB/s.
- End a program from the lists in the panels of memory, processor and graphics card: click it, choose "End task" and confirm. The same menu
  shows it in its folder.
- A button in the panels of memory, processor, graphics card, disks and network opens the Task Manager.
- A recycle bin at the end of the apps: click to open it, drop files on it, empty it from its menu. (Settings → Apps and windows, off)
- A page of the settings, or all of them, can be put back to how they were at first. What you pinned, hid or named stays.

### Better

- The previews of windows and the pictures in Alt+Tab are sharp enough to read. Those on the bar come sooner, and minimized windows have one,
  too.
- Alt+Tab lists windows by when you used them. A video that stays on top is no longer always first.
- On a touchpad lists follow your fingers exactly, a wheel moves as many lines as you set in Windows, and long lists can be dragged by the mark
  at their edge.
- The icons of packaged apps have no square plate behind them any more, and those of Steam games keep their transparency.
- With several screens, each bar shows the wallpaper of its own screen and follows a slideshow, an app moves to the other bar with its window,
  and during a game the numbers go on on your other screens, where the bars take clicks.
- Icons in the background: all of them are there, with a name and with the preview some programs show while you point at them. Their messages
  carry the picture of their program, and a click goes to it.
- The search forgives one slip of the fingers, finds names with accents when you type them without, and knows what was typed on the English
  layout instead of the Russian one. Pages of the settings are found by many more words.
- `localhost:3000`, `192.168.1.1` and addresses of more countries open right from the search, and `wiki …` opens the Wikipedia of your
  language.
- Adding an event understands more ways to say it: "3 p.m.", "tomorrow at 5", "this Friday", "the day after tomorrow". Turkish knows many
  more days and times.
- The home panel grows with your notifications and to-dos where the screen has the room, and the list of a day scrolls.
- The song stays in the pill until the next one begins, without a jump in between.
- Small grey text is easier to read, and black icons in the background are light on dark glass.
- "Close" is the last line in the menu of an app, where Windows has it.
- Times, sums and dates are written the way your language does it.
- The town search takes a state or a country after the name.
- A calendar can be up to 32 MB. One that is larger says so instead of staying empty.
- A calendar can also be a file on this PC, such as one exported from Outlook.
- Smooth does less while nothing changes, during a game and while the screen is off.
- Smooth starts on a fresh Windows, without anything else to install. In the Xbox mode of Windows the bar stays off the screen.
- The size is a slider now, from 70 to 150 %, instead of four steps.
- The settings say so when an island finds no room on your screen.
- Islands can be dragged while the settings are open.
- A click on the Wi-Fi network in use asks before it disconnects.
- The Wi-Fi list says which network is being joined, stays complete meanwhile, and the password can be shown while you type it.
- The wheel turns the volume and the brightness up and down over their sliders in quick settings.
- A right click on a tile opens the page Windows has for it, and on the volume slider the choice of the output.
- The sound page has buttons to the pages of Windows for spatial sound and for an output of its own for each app.
- Mice, keyboards and other devices in the Bluetooth list lead to their page in Windows.
- The battery of a laptop is green while it charges, orange with the energy saver and red when it runs out. Its percentage can always be
  there, only at 20 % or less, or never.
- The symbols next to the clock say what they mean when the pointer rests on them: the name of the network, the volume, the time the battery
  lasts.
- The search in the settings says in which section a result is.
- With floating panels switched off, the panels of the islands grow out of them, too.
- Win+E and the folders in Smooth open with the file manager you use, if it has registered itself for folders.
- A right click on another app goes straight to its menu, without a click to close the first one.
- The highlight glides over the gaps between two rows instead of going out and coming back.
- The pill keeps its width while it shows the volume, so the islands beside it stay where they are.
- Dragging the brightness of an external monitor is quicker.
- Start shows the picture of your account.
- The search also finds the services of Windows, the Run window and "Show desktop".
- What you pin to the Windows taskbar shows up on the bar at once.
- In a menu, typing a letter goes to the next entry that begins with it.
- The program file is smaller than that of 0.6, although there is a lot more in it.
- Text that looks like an access key or a private key is no longer remembered when you copy it. Can be switched off under Settings →
  Privacy.
- The space key, or a click on the picture, shows a copied thing with all the room there is.
- Smooth stays quiet while your screen is shared, recorded or shown by a projector. Can be switched off under Settings → Notifications.
- The notifications of one app are together in Home: the newest shows, and a click on the number lists the rest.
- An app that wants your attention is much easier to spot on the bar.
- When focus ends, Smooth says who wrote in the meantime.
- A file can be taken off the recent ones with a right click. The file itself stays.
- The settings say how to add holidays to the calendar.
- A click beside Alt+Tab closes it without switching.
- Alt+Tab opens a little faster.
- Windows on all desktops are on the bar and in Alt+Tab when Windows is set that way.
- The settings for the icons of the apps have a group of their own.
- Scrolling over an icon in the background goes to its program, some of which change the volume that way, and no longer to the volume of
  Windows.
- The settings say why the glass is solid when transparency is switched off in Windows.
- Buttons with nothing but an icon say what they do when you point at them.
- The lists of the hungriest programs count the helpers of an app to that app, so a browser is one line with all it really uses. Programs
  Windows keeps closed to others, such as the virus scanner, are counted now too.
- The panel of the processor tells how long Windows has been running.
- The GitHub panel shows what you did in the last 7 and the last 30 days.

### Fixed

- Smooth no longer keeps Windows writing to the disk while there are notifications. That could be gigabytes within minutes.
- The taskbar of Windows should no longer flash on a second screen, and it comes back in full, whatever happened to Smooth. If it still flashes
  for you, tell us how your screens are set up.
- Pressing Win over a game or a program that runs as administrator opens our Start instead of the one of Windows, or both.
- Games that take the whole screen for themselves no longer minimize right after they start.
- The bar comes back when Win+D shows the desktop over a game. Overlays of other tools no longer make it go away.
- The bar goes back into place after the screen was off. We could not see this one for ourselves, so tell us if it still happens.
- Two apps with the same launcher no longer share a button, and a pinned app no longer gets a second one when it is opened.
- With a hidden bar at the top, the close button of a maximized window can be clicked again.
- Maximized windows no longer end up below the bar after Explorer was restarted.
- Panels and menus open where their island is going to be, not where it was a moment ago.
- After a menu of the bar closes you can go on typing in the window you were in, and a click on an app brings its window back also when it was
  minimized a moment ago.
- The first letter after Win+Space is no longer lost in Telegram, and programs that listen for Ctrl+Win hear it again. Alt+Shift+Tab goes
  backwards every time.
- The power mode in quick settings is the one Windows uses, and changing it works.
- "Sleep" works on computers with Modern Standby. We could not try this one ourselves, so tell us if it still does nothing.
- Smooth looks at the microphones far less often, so security programs should stop asking about it. The camera icon works again on newer
  versions of Windows.
- Covers that were missing, such as those of Amazon Music, are shown, and a click on a song opens its player also when that only sits in the
  tray.
- Settings, to-dos and the clipboard list are no longer lost when another program holds their file, and one damaged entry no longer costs the
  whole list.
- What is copied while another program keeps the clipboard busy is no longer missed, and Ctrl+V right after choosing something from the list no
  longer pastes it twice.
- Login codes you copy are kept out of the clipboard history of Windows. What you copy from Google Password Manager is not kept in the list.
  Codes that look like a year are found, and a phone number is not taken for one.
- Notifications you cleared stay away after the next start. Those that showed "{title}" show their words, and a click no longer opens a
  different one.
- Events that repeat are on the right days, also around the change to summer or winter time, and a very full calendar no longer makes Smooth
  slow.
- A timer of ".5h" takes half an hour and not five.
- "1h 30" and "1:30:00" work as timers too, and a button starts what you typed.
- Networks whose key has 64 hexadecimal digits can be joined, and a second attempt to join is no longer undone by the first.
- The memory of programs is counted as in Task Manager, and the network shows no false peak after it was away.
- AI limits: the limits of Claude are right when the Claude app comes as a package of Windows, the newest reading of Codex counts, and readings
  that make no sense are left out.
- The calculator takes capital letters and `ln(e)`, and gives no answer to sums that divide by zero on the way.
- The colours and the wallpaper in the pill follow at once when the wallpaper changes.
- The last two icons missing on Windows 10 are there.
- Smooth goes on looking for updates after you switched that on. It looked only once.
- The date and the clock stand on one line. At 100 % the clock could be a pixel lower.
- Wi-Fi networks with other than plain English letters in their name can be joined.
- The switches for Wi-Fi and Bluetooth no longer jump back for a moment after a click.
- Headphones count as connected only when sound can reach them.
- The glass of the bar no longer flashes when something opens above it.
- Windows' question whether a program may make changes comes to the front, instead of waiting behind other windows.
- Smooth starts with Windows again after its file was moved.
- White tray icons turn dark on light glass, so that they can be seen.
- When the picture you chose as the icon of an app is gone, the app has its own icon again, and shortcuts to programs without an icon show
  that of their window.
- The sound after changing the volume plays at the new volume, and not at all while the sound is off.
- Events in calendars that write the time with a small "z" are at the right hour.
- The bars beside the music also dance on headphones and sound cards with many channels.
- A date typed into the search is no longer taken for a sum.
- Store games in full screen are on the bar, and Alt+Tab gets out of them.
- File dialogs no longer leave an empty icon on the bar behind.
- After minimising a window, Alt+Tab goes back to it first.
- Win+← and Win+→ also move windows while a game keeps other shortcuts from working.
- A second click on the button that opened Start or a panel closes it, also when the panel has grown over that button.
- An app that is hidden from the bar shows again when you pin it from Start or the search.
- File Explorer can be pinned and started also where Windows leaves it out of its list of apps.
- On versions of Windows before 24H2 the load of the processor was a few percent below what the Task Manager shows.
- A timer goes on after you sign out, restart Windows or Smooth ends in another way.
- The words next to the pointer follow what they tell about, such as the speed in the tray icon of a VPN.

## 0.6.0

### New

- Smooth speaks 16 languages: English, Czech, German, Spanish, French, Italian, Hungarian, Polish, Portuguese, Vietnamese, Turkish,
  Russian, Japanese, Korean, and Chinese in both ways of writing. It follows the language of Windows, or the one you choose under
  Settings → General.
- "Dentist tomorrow 3pm" works in all of them, and so does a timer. Smooth also understands the languages of the keyboards you have
  installed.
- A button in the corner shows the desktop, and a second click brings your windows back. Turn on "Show desktop" under Settings → Bar →
  Islands. It can be dragged along the bar like the others.
- Win and Alt+Tab can open Smooth in full-screen games too. They follow what you chose under Settings → Shortcuts.
- Win+N opens the notifications, Win+Ctrl+V the volume of each app, and Ctrl+Esc opens Start.
- The clipboard list has a button that clears everything you did not keep, and buttons to copy, keep and delete on the chosen row.
- The limits of Claude can come from the Claude app, without Claude Code. Choose it under Settings → AI limits.
- A click on the cover or the title of a song opens its player.
- Alt+Tab shows a picture of minimized windows.
- Your own events count down in the pill, not only those from calendar links.
- The list of Wi-Fi networks has a button to look again.
- Every download comes with a checksum and a proof that it was built from the public code.

### Better

- The settings stay open next to other windows, so you can look something up while you change them.
- Login codes from notifications are not written to the disk, unless you keep one. Those that older versions kept there are removed.
- Notifications are read only while something shows them, and only when there are new ones.
- The bars of the player follow the music, also when it is quiet or plays on another output.
- Live wallpapers keep moving while a panel is open.
- Panels leave the disks and the power settings alone until something shows them, so they open faster.
- Search finds names with more accents without typing them, and knows more kinds of web addresses.
- Chinese, Japanese and Korean text is drawn inside the field while you compose it.
- Removing Smooth leaves nothing behind that it added elsewhere.
- The language no longer depends on your region. With Windows in English, Smooth is in English.

### Fixed

- The Start menu of Windows should no longer open together with ours. That happened with games like Counter-Strike 2, on a busy PC, and
  next to PowerToys. If it still does for you, tell us in which game.
- Start opens only when Win was pressed alone, not after a longer shortcut.
- The taskbar of Windows hides also when Smooth starts before it. A restart of Explorer is no longer held up, and icons in the background
  come back after it.
- With space reserved for the bar, windows end where it begins again.
- The bar stays while the menu of an icon in the background is open. Their menus open next to them, and a double click reaches them.
- Notifications of Windows make their sound again.
- Smooth joins WPA3 and older WPA networks, and keeps a saved network when joining fails.
- The brightness of a laptop screen is right on battery, and quick settings notice the charger and waking up.
- Previews of windows come back after the graphics driver was reset.
- A window closed in Alt+Tab no longer leaves a gap, and a last row that is not full stands in the middle.
- "Draw on it" opens the picture in newer versions of the Snipping Tool.
- Space on a button no longer types a space into the search field as well.
- Cleared notifications stay cleared.
- The pill names only programs that really use the microphone.
- The limits of Codex come from the newest session of the account you use.
- Events that repeat once a quarter, every two weeks or on extra dates show on the right days.
- Login codes that look like a year are found, and telephone numbers are not taken for one.
- The calculator reads 5,000 as five thousand, and a price is no longer taken for a time.
- A copy of more than 500 files is kept whole.
- "Run as administrator" keeps what a shortcut hands to its program.
- Steam games are in Start once, not twice.

More than fifty people made this version. For the languages, thank you @AlexBrin, @ltwpzhg3794-cmyk, @NikolaJyun, @giorno3247, @nazunamoe,
@networkchannel, @pavelsiller, @ardakrt, @aquirozdev, @DeadforKen, @miguepaintball, @VitorAf0nso, @luh3o, @recn1, @23xjzjdfqif123175,
@Carpethuret and @Taekominami! For everything else, thank you @4i8, @9050nasser, @AakashMutum, @adityasinha-4real, @akashsaladi,
@benoitzelsmann, @BlackSoul1337, @CJKaufman, @cremedebacuri, @Danielxpj, @daviddimi, @demacrook, @DizaDesire, @dxrk666, @fransobral,
@GOLDSTEALTH, @Hasher95, @Incognito391, @Istiak-ahamed, @lemon079, @lunar-me, @mirpri, @MMETehrani, @Normolo, @p4c1f1cu5, @pyrosensei,
@RevKM, @rudycelekli, @saltlake002, @ssh-gaurav, @uqruu8, @vijaydotin, @vladimirdeynichenko, @VoolFI71, @webtools-dotcom, @X1nDi, @Xiasts,
@yrCodem, @yuvrajsarvaiya505-lgtm, @damian5602, @melkor2193 and @brnmadalena, and everyone who wrote down what went wrong!

## 0.5.0

### New

- Icons of programs in the background can be pinned to the bar. Choose "Pin icons" in quick settings, or go to Settings → Bar → Tray
  icons.
- With a bar on every screen, each can show only the apps that have a window there. It is "Open apps" under Settings → Bar.
- Panels can float beside the bar, so nothing on it moves when they open. Turn on "Floating panels" under Settings → Bar.
- The preview of a player has buttons for previous, pause and next, and they reach that player and no other.
- The volume of each app is one click away: the arrow next to the volume in quick settings.
- The size of the app icons on the bar can be chosen, from 16 to 32 pixels.
- A middle click can close an app instead of opening a new window. There is a switch for it under Settings → Bar.
- The disk island can show how busy the disk is instead of the free space.
- The accent can be the one of Windows. That also follows programs with moving wallpapers when they set it.
- The brightness of a screen that shows HDR can be changed.

### Better

- Search finds files on all disks when Windows is set to index them.
- New programs show up in Start within seconds, and uninstalled ones leave it.
- A click on a notification opens what it is about when the program says where that is.
- The bar steps aside for more games, not only those from Steam.
- Another tab or another page of the settings changes only what is new, and the rest no longer blinks. Changing a colour or a size no
  longer takes you back to the top of the page.
- Icons in the notification area are sharp.
- A picture of the wallpaper stands in for the glass on Windows 10, and the icons there are no longer empty boxes. Smooth is still made
  for Windows 11.

### Fixed

- SourceTree and other programs that show their progress on the taskbar no longer crash at their start.
- Menus of icons in the background stay open, and the bar no longer covers their last entries.
- Pinned profiles of Chrome and Brave have their own icon, open, and keep their windows to themselves.
- The bar comes back over maximized windows that draw their own title bar.
- Programs that dim the screen or draw on it no longer make the bar go away.
- Alt+Tab goes to the previous window even when the pointer lies over another one.
- Turning off the bar on other screens no longer crashes Smooth when the settings are open on one of them.
- A laptop beside a bigger screen has its brightness back, and a screen that cannot be dimmed no longer dims another one.
- Events made in other time zones show at the right time. Events on weekdays stay away from the weekend, and those that give their length
  have one.
- "timer 1.5h" runs for an hour and a half, not for fifteen hours.
- A screenshot flies into the pill once, not twice.
- The preview of a colour stays in sight while you pick it.

Most of this was made by people who joined in since the last version. Thank you @yanexx01, @W4L0KI, @marotherwise, @ardakrt, @till-tus,
@AetherLapse, @usopp-sama, @VitorAf0nso, @desmonub, @juminai, @MihCWats, @samu-el, @Kukzze, @yrCodem, @uqruu8, @arex6240,
@Jnyananjan, @dlndaii, @n3vzery, @electr0x0 and everyone who wrote down what went wrong!

## 0.4.1

### Fixed

- Maximized windows end where the bar begins. The space for the bar was not kept before, so it covered their edge.
- Pinned programs like Steam and Proton VPN have their icon back, and open with a click.
- Icons of programs in the background stay in the list. Some of them, Proton VPN for one, were gone after a moment.
- Windows of programs that run as administrator come back when you click them on the bar.
- Pins keep the order they have on the Windows taskbar, also when some of the programs are open already.
- Smooth no longer closes right after its start on some versions of Windows when there are a few notifications.
- The bar no longer waits for the Windows taskbar to answer. That could make it hang, most of all on older versions of Windows 11.
- Events that repeat every month show all their dates, and "the second Tuesday" or "the last working day" are understood.

### Better

- Win+B goes to the icons of programs in the background. The arrow keys move between them, and Shift+F10 or the menu key opens their
  menu.

Most of this comes from people who found the cause or sent the fix. Thank you @sakazux, @sh-ayu, @pyrosensei, @pabloescobar-reborn,
@sivasaiboggu and @MortezaFp!

## 0.4.0

### New

- Win+V opens what you copied: texts, links, colours, files, and pictures large enough to see. Type to search, and Enter puts it
  right where you were typing. What you need often can be kept for good.
- A screenshot flies into the pill and waits there for a few seconds. Drag it into a chat or a folder, or point at it for a closer
  look and draw on it. It goes away by itself and stays in the list. If you would rather not see it, there is a switch under
  *Settings → Notifications*.
- Everything in the list can be dragged out into any program.

### Better

- The bar no longer comes out over a game or a video in full screen when the pointer gets to the edge of the screen.

## 0.3.1

### Better

- A program started from Start, from search or from the bar has the keyboard at once. Before, you often had to click into it first,
  most of all with browsers.

## 0.3.0

### New

- The menu of an app in Start and in search opens the location of its file, and uninstalls it after a question. Apps from the Store
  also have a way to their settings there.
- The menu of an app on the bar opens the location of its file too.

### Better

- Menus over a panel are frosted, so that the text under them no longer shines through.

## 0.2.0

The first version to download, and the first that can replace itself with the next one.

### New

- Smooth looks for new versions. The pill says when there is one, a click shows what is new, and one more click brings it. If the
  new version does not start, the old one takes its place again.
- Windows can be moved by dragging their preview out of the bar, also to another screen.
- The agents of T3 Code can speak up in the pill when they need an answer. It is off until you switch it on under Notifications.
- Apps found by searching can be pinned to Start.

### Better

- Alt+Tab lays windows out wider than tall, so two or three of them are next to each other.
- A bar that hides comes back faster, and spreads out from where the pointer is.
- AI limits take less room: small rings on the bar, everything else after a click.
