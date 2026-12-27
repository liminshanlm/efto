# efto Help

efto is a Windows launcher (macOS support in progress: the CLI and search/launch/plugin chain work today, GUI tracked in `docs/macos-support-plan.md`): press `Alt+Space`, type, and press Enter to launch apps or run actions. Version 0.1.0.

## 1. Getting Started

1. Press `Alt+Space` to open the search box (change the hotkey in Settings → Launcher).
2. Type an app name, pinyin, initials, URL, file path, or built-in command.
3. Press `Enter` to run the selected item, `Esc` to clear the input, or `Esc` again to hide the window.
4. Mouse: copyable rows (calculator, timestamps, command output) copy on **single click**; apps, plugins, and files run on **double click**.
5. Use `↑` `↓` or `Ctrl+P` `Ctrl+N` to move, or scroll with the mouse wheel.
6. Pressing `Enter` right after typing waits for the results of the current input instead of running a stale row; `Enter` while an IME composition is active only confirms the composition.

| Key | Action |
| --- | --- |
| `Alt+Space` | Show / focus the search box |
| `Enter` | Run the selected item; with no results, open the input as a path or URL |
| `Esc` | Clear input; hide the window when empty; cancel a running command |
| `↑` `↓` / `Ctrl+P` `Ctrl+N` | Move the selection |
| `←` `→` | Move horizontally in the default panel |
| `Shift` | Hold to preview; press again to close |
| `Alt+1..9` | Run the Nth row in the search results; in the default panel, run the Nth favorite tool |
| `Tab` | Open the file action menu on a file result |
| `Ctrl+Enter` | Add a file result to the file buffer |
| `Alt+R` | Rebuild the app index |
| `Alt+P` | Open Settings |

The Universal Actions hotkey defaults to `Ctrl+Alt+Space` (toggle or change it in Settings → Launcher; not available on macOS):
select text in any app, press it, then copy, paste back into the foreground window, search the web,
or open the selected link/path. With a model configured in Settings → Model and the translation
(`translate`) / AI chat (`ai-chat`) plugins installed, the menu also offers "Translate selection"
(results inline in the main window) and "Ask AI" (opens the AI plugin with the selected text).
Actions follow the content type: a full valid `http(s)://` URL -> open/copy/web search; a JSON
object or array that parses completely -> copy/paste as plain text/web search/Format JSON/Compact
JSON/translate/ask (malformed JSON falls back to plain text); Format uses a two-space indent and
Compact removes only whitespace outside strings - big integers, duplicate keys, key order and escape
sequences are kept verbatim, and content that cannot be handled losslessly is refused with a reason.
The result is shown as a plain-text preview: Enter copies it (with a hint, preview kept), Esc goes
back to the action list and a second Esc closes the window; the original text is never rewritten.
Plain text -> copy/search/translate/ask; an explicitly picked image file ->
preview/copy path/show in folder/open; any other file -> copy path/show in folder/open. Only the
Universal Actions hotkey and explicitly picked files (the system file dialog) create a context
session - a path typed as text is never read from disk. A failed capture (clipboard unchanged)
never builds recommendations from the stale clipboard; closing the menu releases the session ref.

The selection-translate hotkey defaults to `Ctrl+Alt+T` (change it in Settings → Launcher; leave it empty to unbind):
select text and press the shortcut to translate it in the translation window. With nothing selected you only get a
"no selected text captured" notice; the previous clipboard content is never translated in its place.
Selections longer than about 8000 characters are truncated.

## 2. App Search and Launch

- The index covers Start Menu, Desktop shortcuts, registry App Paths, and common install folders; `.lnk` files are resolved to their real targets.
- Pinyin, initials, and subsequence matching are supported, e.g. `wx` or `weixin` both find WeChat.
- Usage frequency affects ranking, so frequently launched apps move up over time.
- In Settings → Index you can:
  - choose which entry sources are indexed;
  - toggle registry indexing and install-folder scanning;
  - add custom index folders;
  - set the refresh interval; `0` means manual rebuild only (`Alt+R`).
- Built-in ignore rules skip uninstallers, help files, and similar noise; custom folders use the same rules.

## 3. Open Directly

No index is needed for these inputs:

- Full URLs: `https://example.com`, `http://...`.
- Windows Settings: `ms-settings:display`, `ms-settings:windowsupdate`. Typing just
  `ms-settings:` lists common pages; keep typing (e.g. `ms-settings:blue`) to filter.
- Existing files or folders: `C:\Windows`, `D:\project\readme.md`.
- User paths starting with `~`: `~\Downloads`, `~\.efto`.
- With no results, `Enter` retries the input as a path or URL.

## 4. Built-in Sources and Strict Rules

Built-in sources appear only when the input matches their rules, so they never hijack app search:

- **Calculator**: the whole line must be a valid expression (`12*3+7`, `sqrt(2)`); plain text with letters never triggers it.
- **Timestamps**: decimal digits in the valid seconds/milliseconds range; ordinary numbers like `2026` are not misread.
- **System time formats**: eight fixed formats (`2026-11-19`, `2026/11/19 08:30`, `08:30:00`, …) only when the whole line matches.
- **File search**: Everything (`es.exe`) on Windows, the built-in Spotlight (`mdfind`) on macOS. File rows are appended after app results and score below every app entry; they never push apps out.
  - On macOS Desktop / Documents / Downloads are searched by default, with `node_modules`, `.git` and system caches skipped. Add more folders under Settings → General → File Search (Spotlight).
- **Browser bookmarks**: Chrome / Edge bookmarks participate only when "Search bookmarks" is enabled, and also rank after apps.
- **Open windows**: with 2+ characters, visible top-level windows are matched by title / process name and appended below app entries with a low score; `Enter` brings that window to the front (minimized windows and efto's own windows are excluded). No window rows are added when a command, web search, system command or `ms-settings:` prefix takes over. Use `efto-cli search <query> --kind window` to filter to window rows only. If only the app can be brought forward but the specific window cannot be raised (e.g. Accessibility is not granted), the UI reports "app activated but the window was not raised" instead of claiming a successful switch.
- **Snippets**: appear only when the input exactly equals a snippet keyword; prefixes or extra text never trigger.
- **Web search**: type `<keyword> <text>`, e.g. `g rust lifetimes` or `wiki Eiffel`. The keyword must be the first token and text must follow; once matched, local results are hidden.
  - Typing the keyword alone shows a usage hint row ("Search Bing…") without displacing local apps; pressing `Enter` on it only echoes the usage.
  - Default keywords: `b` Baidu, `g` Bing, `gh` GitHub, `wiki` Wikipedia. Add or edit them in Settings → Web Search; URLs use `{q}` as the placeholder.
  - When nothing local matches, enabling "Fallback search when empty" appends one search row for the fallback engine; it always ranks after real results.
- **System commands**: appear only when the whole input equals one of: `sleep`, `restart`, `logout`/`logoff`, `emptytrash`, `screensaver`; press Enter to run.
  - Restart, log off, and empty Recycle Bin ask for confirmation first; cancel does nothing. Inputs with extra text such as `sleep now` never trigger.

## 5. Shift Preview

- Hold `Shift` to preview the selected item; releasing does not close it, pressing `Shift` again does.
- While typing with an IME (composing, or within 0.7s of the last keystroke) `Shift` only switches Chinese/English and does not open the preview; pause briefly and press again.
- Supports text, images, video, web pages, PDF, local HTML, and file properties.
- Web previews show Open / Close buttons; `Shift` also closes them.
- Results that cannot be previewed (plugin actions, commands, web-search suggestions, copy items) show a short "cannot be previewed" hint instead of doing nothing.
- When the preview takes focus, "hide on blur" is suppressed; return to the search box to continue.

## 6. Favorite Tools

> On macOS today: search/launch apps, calculator & time, command source, plugins, clipboard
> history, snippets, lock screen, window tiling/half-screen/minimize/restore, Universal Actions,
> file buffer, the shortcut guide, system commands (sleep/restart/log out/empty trash/
> screensaver), file search (Spotlight), System Settings search, the hosts plugin, and window
> list/focus. Window tiling and keyboard simulation and screenshots need Accessibility / Screen Recording in
> Settings → Permissions.

The default panel (empty input) contains "Recent" and "Favorite tools":

- **Screenshot**: select a region — while no tool is active the window under the cursor is highlighted automatically (element detection is optional; switch Off / Windows only / Windows + elements in Settings → Screenshot → Target detection; element detection needs Accessibility permission on macOS), showing its size and kind, and a click selects it while dragging still takes priority — then drag inside the selection to move it as a whole (annotations move with it), drag any of the 8 handles on the edges/corners to resize it (opposite edge fixed, may flip; annotations stay put), nudge the selection with arrow keys or `WASD` (1 px, `Shift` 10 px), or drag the empty area to select again; annotate from the toolbar — rectangle/ellipse/arrow/pen/highlighter/mosaic/text/eraser/line/number (number keys `1-9`, `0`; hold `Shift` to snap a line to 45° multiples; double-click a number badge to edit its number or note), an 8-color palette, three stroke widths, and `Ctrl+Z`/`Ctrl+Y` undo/redo. Annotations are baked into the copy/save/pin output. Scrolling long screenshots are also supported (not combinable with annotations): after clicking "Long shot" efto scrolls and stitches automatically, and the control strip at the selection's bottom-right can pause/resume or switch to manual scrolling (`Space` toggles pause, `Esc` cancels); failures and the length cap are reported in the status and notification. On macOS automatic scrolling needs Accessibility permission in Settings → Permissions and falls back to manual mode with a hint when not granted. Save location, format and filenames are configured in Settings → Screenshot. Once pinned, scroll to zoom (`+`/`-`/`0` work too) and `Ctrl+scroll` to adjust opacity (`Ctrl+↑/↓` work too); session-only. The toolbar "OCR" button writes the current selection (annotations included) to a temporary PNG and opens the OCR plugin to recognize it; if the OCR plugin is missing or unusable, an explicit error is shown and the selection stays.
- **Clipboard**: records text, images, and file lists; click to copy, `Ctrl+Enter` to copy and paste into the foreground window, `P` to pin, `Delete` to remove.
- **Lock screen**: lock Windows immediately.
- **Window actions**: selecting it opens a submenu — grid tiling (Tile windows), minimize other windows (keeping the one under the search box), minimize all windows, left/right half, and undo the last tiling. Grid tiling only touches the search box's monitor; minimizing applies to all monitors; minimized windows are skipped, and efto, the desktop, and the taskbar never participate. Per-tool hotkeys still tile directly without opening the menu.
- **Shortcut guide**: remembers the app that was in front before efto opened, then lists its shortcuts in a separate window. Switch apps from the dropdown, filter inside the window, press `Esc` to close. Built-in coverage includes Windows, Office, browsers, VS Code, Photoshop, Figma, IDEA, and Trae; apps that are not covered fall back to Windows shortcuts.
  - Override or extend the built-in data with `~/.efto/shortcuts/<exe>.json`: groups with the same name merge by `keys` (user data wins), new groups are appended, and a broken file only affects itself.
  - The CLI can import the same format: `efto-cli import-shortcuts --file <path> --json` (reads stdin when `--file` is omitted; `--dry-run` reports without writing).
- **Snippets**: maintain keywords and bodies in Settings → Snippets; bodies support `{date}`/`{time}`/`{datetime}`. Type the exact keyword and press Enter: the expanded text is copied and pasted back into the previous window. There is no system-wide per-keystroke expansion.
- **File buffer**: batch operations for multiple files. Press `Ctrl+Enter` on a file result or choose "Add to file buffer" in its action menu, then open "File buffer" from the default panel to copy to clipboard, copy to…, move to…, delete to Recycle Bin, or clear.
- **Color picker**: freezes the current screen when opened, shows the pixel under the cursor in a magnifier with HEX/RGB, and copies HEX on click or `Enter`; `Esc` cancels. Animated/video colors are read from the frozen frame. Not in Quick Tools by default; enable it in Settings → Quick Tools.
- **Sticky note**: creates a new always-on-top note each time; click the title to rename it (blank shows "Note"), text autosaves, the title bar drags the window, `▾` collapses the body down to the title bar and `▸` expands it again, and `×` closes and deletes that note. Multiple notes can be pinned at once and are restored at their last positions and collapsed state after restart. Not in Quick Tools by default; enable it in Settings → Quick Tools.
- **System status**: search for "system status", "sysstat", "cpu" or "memory" and press Enter to open a window with CPU (overall and per core), memory, disk usage per volume, battery, network interfaces and default route, GPU model and utilization, and the top 5 processes (sortable by CPU or memory). It refreshes every second while visible and stops sampling once hidden; "Pause" freezes the readings, and `Esc` or "Close" only hides the window. Anything unreadable shows a concrete reason (a desktop shows "No battery detected"), never a fake 0. Not in Quick Tools by default; enable it in Settings → Quick Tools.
- Custom apps/plugins can also join Quick Tools; run them with `Alt+1..9` on the default panel, or select with `←` `→` and press Enter.
- Reordering: **drag the tiles directly on the default panel** (saved on drop), or use Settings → General → Quick Tools → Panel order. The order drives the panel layout and the `Alt+1..9` mapping.
- **File actions**: press `Tab` on a file result (or click the `⋯` at the row end) to open the action menu: open, open with, reveal in Explorer, copy path, copy file, add to buffer, copy to…, move to…, delete to Recycle Bin.
- **Window actions**: press `Tab` on a window-title result to expand its action menu (switch to this
  window, minimize, plus actions declared by plugins); `Esc` goes one level up and restores the selected row
  from before the menu. Running an action for a window that has since closed reports a clear
  "stale" error. On an app result, `Tab` also offers the built-in "open", "reveal in folder"
  and "copy path" entries. Menu actions list built-ins first, then by stable id; plugin actions come only from
  the manifest's `actions` (the host never runs a plugin just to build a menu), and execution
  re-checks the target, plugin enabled state and permissions - a disabled or revoked plugin can no
  longer run from an old menu.
- **Result preferences**: press `Tab` on an app result; the end of the menu offers "bind the
  current query as an alias", "pin as the top hit for the current query" and "hide this result".
  Aliases match the exact word only (`wx` matches `wx`, no prefix expansion); a pin wins over
  query learning; a hidden result no longer shows up. Settings -> General -> "Result preferences"
  lists them and lets you remove or restore. Preferences are stored by stable id and never rewrite
  plugin manifests; a target that disappeared (e.g. uninstalled) is simply inert and is never
  re-bound by name. Reserved entries (`>` commands, calculator expressions, system time and
  timestamps) cannot be claimed by a binding word.
- Custom apps and plugins can be added as favorite tools; press `Alt+1..9` or use `←` `→` and Enter.
- **Per-tool hotkeys**: bind global hotkeys to screenshot, clipboard, lock screen, window actions, shortcut guide, snippets, and file buffer in Settings → Tool Hotkeys, so one press runs the tool without opening the search box. They default to `Ctrl+Alt+1…7` in that order; color picker, sticky note and system status do not take a default hotkey but can be bound on the same page. Click a field and press the combination to record it. Leave a field empty to unbind; combinations that duplicate the launcher or Universal Actions hotkey are discarded.
- Recent items can be cleared at any time.

## 7. Plugins

- Plugins are described by `efto-plugin.json` and load automatically from the plugin folder; import and inspect them in Settings → Plugins.
- A trigger keyword opens the plugin; command aliases are supported.
- Plugins can register dynamic results, open their own UI, and call `efto.*` capabilities (notifications, clipboard, files, HTTP, AI, …).
- TypeScript is type-stripped only, with no runtime code generation: `enum`, value `namespace`, decorators, and JSX are rejected.
- **Plugin permissions**: a plugin declares the controlled capabilities it needs in `permissions`
  (`network`, `exec`, `file`, `clipboard`, `context`, `ui`). **Plugins bundled with efto are open
  by default**: every capability they declare works right away, with no manual approval.
  Settings -> Plugins has a
  "Permissions" section per plugin showing the requested scope and pending state; tick the ones
  you want and press "Approve selected scope". "Revoke grant" takes effect immediately. Grants
  are stored per plugin id plus a content digest, so **replacing the content under the same id
  never inherits the old grant** - you must re-confirm. Older plugins without a `permissions`
  field enter pending review with migration guidance and all their controlled capabilities are
  refused (nothing is silently allowed). A bundled plugin is labelled "Open by default" only
  while it has no grant record and can still be revoked; once revoked it stays revoked across
  restarts until you confirm it again. A bundled plugin that was previously approved must be
  re-confirmed after its content changes; the Permissions section then offers approval instead
  of only revocation.
- **Plugin sources and updates**: plugins never touch the network by default. After you configure an
  HTTPS source in Settings -> Plugins -> Sources and updates and press "Check updates" it goes
  online; the source index is Ed25519-signed and verified with a pinned public key. Each available
  update shows its version, current source and **new permissions** and must be confirmed
  individually. An update unpacks into a staging area to verify manifest and digest, then backs up
  the previous version before switching; any failure (bad signature/digest, downgrade, path
  escape, unapproved new permissions) keeps the original version, and a failed switch restores the
  old package. Local imports also record source type and content digest, so an installed plugin's
  origin and previous version stay visible offline.
- **Config portability**: Settings -> About -> Config portability exports / imports a portable JSON
  config. It carries only appearance, hotkeys, plugin command aliases, result preferences (exact
  alias / pinned / hidden), UI preferences and the plugin list (id and version only); it never
  carries API keys, plugin grants, history or clipboard, the index, plugin private data or local
  paths. An import is previewed first (add / overwrite / same / conflict / unsupported) and applied
  only after you confirm; conflicts keep the local value, conflicting hotkeys are skipped and
  missing plugins are listed only (nothing is installed or downloaded). A newer config version or a
  corrupt file is rejected; the previous config is backed up and restored if writing or rebinding
  hotkeys fails.
- **Cross-plugin handoff**: a plugin declares which content kinds it accepts via `accepts`
  (`text` / `file` / `image`). A producer calls `efto.pipeline.offer` to publish one typed result;
  the user picks the receiver from "next step", and that receiver claims it **once** with
  `efto.pipeline.take` (one-time reference valid for 60 seconds; cancel, expiry, or disabling the
  producer invalidates it). Text is capped at 1 MiB; files and images are passed as path
  references and originals are never modified; content never goes into logs.

- **Next-step menu**: after a plugin explicitly offers content (text / file / image), press `Tab` on its result
  row to open "Next step" and pick a compatible, enabled receiver (arrows to move, Enter to confirm, Esc to cancel and
  restore the result). The host launches the receiver once and the receiver takes the content once; the menu shows
  only the source and receivers, never the text or paths. Expiry, missing permission, disabling or launch failure
  cancels the transfer with a notice; when no content is offered, `Tab` keeps its old behaviour.
- **Workflows** (`wf` / 工作流): chain 1-10 text transforms (upper, lower, trim, JSON pretty,
  length), each taking either a constant or the previous step's output, saved with a name and a
  trigger word. Every step re-checks permissions and stops the remaining steps on failure,
  revocation or cancel (no retry, no rollback). The first version has no branching, loops,
  scheduling or arbitrary scripts; definitions live in `~/.efto/workflows.json`. Use
  Settings → Workflows to create (blank or the Trim → Pretty JSON template), rename, duplicate,
  reorder, delete and test-run them; a test run only runs the saved version (save unsaved drafts
  first), shows each step's succeeded/failed/not-run state with output or reason, lets you copy the
  result, and a cancel affects only that run (later steps never execute).
- There is no Node/npm: plugins run in an embedded V8 and cannot `require` CommonJS packages.
- **OCR**: type `ocr` to open the plugin, then pick, drop, or paste an image to recognize text, a table, or a formula. Local recognition is preferred by default (PP-OCRv6 models ship with the plugin; the image never leaves the machine and no network is needed). Local recognition requires Node.js or Python configured and detected in Settings → Runtimes; without one the local option is disabled and the online model is used (configure a default vision-capable model in Settings → Models). The engine bar switches between Local / Model / Auto and the choice is stored by the plugin. In local mode the formula tab is disabled with a "formula recognition requires the model" hint; tables are output as aligned tab-separated text with a "Copy as CSV" button that pastes into Excel column-aligned. After recognition, use the "下一步" (Next step) button in the result bar to hand the visible text to a receiver Translate within 60 seconds. Review the text and service, then click Translate or press Ctrl+Enter.
- **Markdown**: type `md` / `markdown` to open the plugin with document / edit / source modes (`Ctrl+E` cycles through them). Edit mode puts the source on the left and a live preview on the right. Open a file or drop one into the window to edit and save it back, or export standalone HTML / print it; saving a new document uses the system save dialog. Rendering covers nested lists and tasks, nested quotes and GitHub Alerts, Setext headings, footnotes, `==highlight==`, backslash escapes, autolinks, escaped pipes and padded columns in tables, and both ```` ``` ```` and `~~~` fences; a leading YAML Front Matter block is rendered as a key/value metadata card (lists become tags; quotes, block scalars and nested mappings are supported; unparseable input falls back to a raw code block); headings get anchors and `#id` links scroll to them. Fenced code is lightly highlighted per language with a language label and a "Copy" button; copying prefers `efto.copyText`, falls back to the clipboard with an explicit notice if that fails, and exported HTML carries the same highlight styles. Preview search (`Ctrl+F`) supports case-sensitive / whole-word toggles, previous / next, hit counts and a "showing first 2000 matches" notice, with `Enter` / `Shift+Enter` to cycle and `Esc` or the close button to clear highlights. The top-bar settings button opens reading settings: theme (follow efto / light / dark / paper), font size (15 / 17 / 19px), content width (standard 780px / wide 1000px / full), line height (compact / standard / loose), alignment (left / justify) and autosave; settings persist in `localStorage` under `efto.markdown.prefs.v1`, the theme and typography apply before the first frame, and `auto` follows efto's light/dark state and system preference changes. Long links, code lines and wide tables wrap instead of scrolling sideways. When the document has headings, a small icon on the right edge reveals an outline on hover; scrolling the preview highlights the current section, and clicking an entry jumps there. The source in edit mode (left pane) and source mode is syntax-coloured the way mainstream editors do it: markers such as `#`, `-`, `>` and code fences stay muted while headings, bold/italic text, inline code and link URLs get their own colours. Pressing Enter in a list item continues its marker, Enter on an empty item leaves the list, `Tab` / `Shift+Tab` indent or outdent by 2 spaces, `Ctrl+S` saves immediately, and toolbar insertions preserve the native undo stack (`Ctrl+Z`). With autosave on, edits idle for 1.5s save silently when the document has a path and the IME is not composing, showing "已自动保存"; new documents without a path are not autosaved; a failed save marks the status bar red and keeps the dirty flag. If another program changes the file, unsaved edits bring up a banner offering reload / ignore, while a clean document reloads automatically preserving scroll position and shows "已自动重新加载". In edit mode the two panes scroll together; the preview only swaps changed blocks and the source only repaints changed lines, with documents over 200 KiB degrading automatically (source colouring skipped, preview debounce relaxed).

## 8. Settings

Settings has nine pages:

- **General**
  - Appearance: theme (system / dark / light); accent color (`#rrggbb`, empty uses the built-in accent, "Default" clears it); panel opacity (60–100, default 90, main search panel only); UI scale (100 / 110 / 120%, overlay windows such as the screenshot, color picker and pinned image are not scaled). All three apply immediately and propagate to every built-in window.
  - Launcher: global hotkey, Universal Actions hotkey and toggle, selection-translate hotkey, max
    results, hide on blur, always on top, launcher monitor (keep current / follow pointer / follow
    foreground window / fixed monitor with index 0-15; affects only the search window, centers within
    the target monitor's work area at its DPI and never overflows; a missing fixed monitor falls back
    to primary temporarily and returns when reconnected), "Restore focus after cancel" (Esc or the
    hotkey again hands focus back to the pre-summon window; clicking elsewhere or launching an app
    never steals focus), launch at login.
    Launch at login writes only efto's own user-level config, no admin rights and no scheduled task: an `efto` value under
    `HKCU\...\CurrentVersion\Run` on Windows, `~/Library/LaunchAgents/app.efto.launcher.plist` (`RunAtLoad`) on macOS;
    both take effect at the next login. The switch applies immediately, no "Save" needed. If the program moves (different
    folder, a rebuilt debug binary), the next start rewrites the config to the current executable; a disabled entry is never
    turned on by that. Disabling efto on Task Manager's Startup tab is a separate mechanism, so Settings still shows it as enabled.
  - Favorite tools: toggle screenshot, clipboard, lock screen, tile windows, shortcut guide, snippets, file buffer, color picker, sticky note and system status; the "Panel order" list below reorders them by dragging the handle on the left (order = panel layout and `Alt+1..9` mapping).
  - Index: entry sources, auto refresh, change watching (file changes under the Start Menu and
    indexed folders update the index incrementally by fingerprint - only changed folders are
    rescanned, bursts are coalesced over 500 ms; when watching is unavailable it falls back to the
    interval above and the settings page shows the reason), registry index, install-folder scan,
    custom folders.
  - Query habits: off by default. When on it stores, locally only, how often you launched an app
    for a 1-16 character alphanumeric query word and reorders existing app candidates within the
    same match level (exact matches are never overtaken; file/time/calc/plugin rows do not move).
    No commands, paths, plugin params or failures are stored; at most 500 words, entries expire
    after 31 days, and the Clear button wipes them immediately.
  - Browser bookmarks: whether to search them.
  - Everything: status of the app and `es.exe`; install automatically, or fall back to a manual `es.zip` download / local file (sha256 is still verified).
  - Command execution: see section 13.
  - Screenshot: save location (use "Change…" to pick a folder; empty means `efto/Screenshots` under the system Pictures folder, falling back to Pictures and then `~/.efto/Screenshots` if not writable), output format (PNG / JPEG with a 60–100 quality level, default 90), filename templates for screenshots and long screenshots (support `{date}`, `{time}`, `{datetime}`, `{seq}`; defaults `Screenshot_{datetime}` / `LongShot_{datetime}`; illegal characters become `_`, duplicates get `_2`…), "Also save when copying or pinning" (off by default), and target detection (Off / Windows only / Windows + elements, default Windows only). Applies immediately after saving.
  - Language: system / 简体中文 / English.
- **Snippets**: maintain keyword, title, and body; keywords cannot contain spaces and must be unique.
- **Web Search**: manage search engines (keyword, name, URL containing `{q}`), the empty-result fallback toggle, and the fallback engine.
- **Tool Hotkeys**: bind independent global hotkeys to the 7 built-in tools.
- **Workflows**: create, edit, duplicate, delete and test-run 1-10 step text workflows whose actions
  come from the fixed `wf.*` catalog. The first step only takes a constant; later steps take a
  constant or the previous step's output; constants are stored locally in `~/.efto/workflows.json`.
  A test run only runs the saved version and shows each step as succeeded / failed / not run with
  output or reason; the result is copyable, the cancel button stops only that run and later steps
  never execute; leaving the page with an unsaved draft prompts first.
- **Plugins**: import plugins, list installed plugins, disable / re-enable each one (disabled plugins drop out of search and can't be triggered; their files stay), open the plugin folder.
- **AI chat and plugin watchdog**: AI chat opens in Agent mode by default, with local tasks and attachments handled by the agent but every terminal command still confirmed individually. Toggle Agent next to the composer to switch back to ordinary chat (image input, document OCR, streaming answers); the choice lasts only in that window and reopening returns to Agent. The plugin watchdog terminates continuous JS execution after 3 seconds by default. Asynchronous capability requests without an explicit deadline wait up to 2 minutes by default; on expiry only that request is rejected and late results are dropped, without undoing external side effects.
- **Long Agent commands** show elapsed time after 5 seconds. Expand the terminal log to see output. After 60 seconds the command continues in the background and keeps the chat busy. You can minimize the window. Agent resumes automatically when the command finishes. Every 30 minutes you have 120 seconds to approve more time while execution continues. Closing the window, stopping the command or letting approval expire ends the task. Changes already made remain in place.
- **Runtimes**: Node.js and Python interpreter paths, with a check button. When left empty, efto auto-detects them from the system PATH at startup; you can still edit them. If a runtime is missing or fails the check, the card shows install guidance and a download link (Node.js LTS; for Python, tick "Add python.exe to PATH" during setup).
- **Models**: OpenAI-compatible model list and default model for `efto.ai.chat`.
- **About**: shows the current version; the Performance probe switch below it is off by default
  (when on it writes only anonymous session ids, segment names and milliseconds - no query text,
  nothing uploaded).

Changes apply immediately; hotkey and theme changes propagate to all windows.

## 9. Tray Menu

Right-click (or left-click) the tray icon:

- **Show search box**: same as the hotkey.
- **Settings…**: open Settings.
- **Help**: open this window.
- **Quit efto**: stop the plugin runtime and exit.

## 10. CLI

Call efto without the GUI, for scripts and agents. The CLI lives in `efto-cli.exe`, a console
program sitting next to `efto.exe`: the desktop app itself is a GUI binary with no console
window, so the command line is a separate executable. Arguments are the subcommand directly —
no extra `cli`:

```powershell
efto-cli index --json
efto-cli search "chrome" --limit 5 --json
efto-cli launch --id <hit-id>
efto-cli plugins --json
efto-cli plugin-run <plugin-id> --wait-ms 3000 --json
efto-cli plugin-init my-plugin
efto-cli plugin-check my-plugin --json
efto-cli plugin-dev my-plugin
efto-cli plugin-grant translate --permissions network --json
efto-cli run-command "git status" --json
efto-cli import-shortcuts --file shortcuts.json --json
efto-cli bench --json --probe on
efto-cli capabilities --json
```

- Exit codes: `0` ok, `1` execution failed, `2` bad arguments, `3` not found, `4` plugin execution
  timed out (terminated by the watchdog; distinct from a normal failure - `plugin-run --json` also
  carries an `exec_timeout` field).
- Most subcommands accept `--json` for machine-readable output.
- `--dry-run` prints the action instead of running it (`launch`, `files`, `action`, `focus`, `run-command`, `import-shortcuts`).
- `import-shortcuts` takes the same JSON shape as `~/.efto/shortcuts/<exe>.json`:
  `{"app":{"exe":["trae cn.exe"],"name":"Trae"},"groups":[{"name":"Editing","items":[{"keys":"Ctrl+Enter","action":"Insert a new line"}]}]}`.
  Rows merge by group name plus `keys`, imported data wins, and re-importing is idempotent; `capabilities --json` embeds the full example.
- Use `capabilities --json` to list every subcommand and flag supported by this build.
- `bench` runs the launcher performance baseline: a fixed 1000-app fixture, 5 warm-up rounds then
  50 samples per group, 20 independent cold launches, and a JSON report with hardware, version,
  sample counts, P50/P95, failure counts and the suggested P95 budgets (cache start 500 ms, wake
  80 ms, input 50 ms, empty-plugin first 150 ms / reuse 30 ms), listing the delta when over budget.
  The probe is off by default and writes no samples; turn it on under Settings > About > Performance
  probe or with `EFTO_PERF_PROBE=1` (`bench --probe on|off|auto` overrides per run). Samples hold
  only an anonymous session id, segment name and milliseconds - never query text.
  Script entry point: `scripts/bench-launcher.ps1`.
- `plugin-init <dir>` scaffolds a minimal runnable plugin: `efto-plugin.json`, `main.ts`
  (TypeScript stripped by the embedded SWC - **no Node/npm/tsc needed**), `README.md`,
  `efto.d.ts` and `logo.png` (rounded, transparent corners). A non-empty target directory is
  refused and left untouched. `plugin-check <dir>` validates the manifest, entry, TS transpile
  and the icon file: `enum` / value `namespace` / decorators / JSX fail with the file and
  line/column (use a const object instead of `enum`). `plugin-dev <dir>` watches the directory,
  coalesces changes and replaces the instance only when validation passes, keeping the last
  good version on failure; each round reports files, stage (manifest / transpile / restart /
  start) and elapsed time. Ctrl+C or the `--wait-ms N` budget stops watching with no leftover
  process.
- `plugin-grant [<plugin-id> --permissions a,b | --revoke]` manages plugin capability grants: with
  no arguments it lists each plugin's declared and granted scope (`pending_review` marks the ones
  awaiting confirmation); `--permissions` approves (every entry must be declared in the manifest,
  otherwise it errors); `--revoke` removes the grant. The CLI is non-interactive: without a grant
  the controlled capability fails with an explicit error instead of hanging on a prompt. Grants
  are stored per plugin id plus a content digest in `~/.efto/plugin-grants.json`.

## 11. Data and Configuration

- Data root: `%USERPROFILE%\.efto`
  - `settings.json`: all settings.
  - `snippets.json`: snippets; `shortcuts/`: user overrides for the shortcut guide.
  - `clipboard.json` and `clipboard-images/`: clipboard history and images.
  - Index cache and usage history: rebuilt on next start if deleted.
  - Plugin data, pinned images, and more.
- `EFTO_PLUGIN_DIRS`: extra plugin folders (`;` separated).
- `EFTO_LOCALE`: override the locale identifier.
- `RUST_LOG`: log level, e.g. `RUST_LOG=debug`; logs go to stderr and never pollute `--json`.

## 12. Known Limits and Troubleshooting

- **No Node runtime**: plugins only use efto capabilities; CommonJS packages are unavailable.
- **TS is type-stripped only**: no tsc output; `enum`, value `namespace`, decorators, and JSX fail with an explicit error.
- **File search needs Everything**: without it or `es.exe`, file results are absent; install `es.exe` from Settings, or use the manual download / local install fallback.
- **Some UWP apps may be missing**: Store apps without classic shortcuts may not be indexed; recreate a Start Menu shortcut.
- **Hotkey conflicts**: if another app owns the combo, startup logs an error; pick another combo and save.
- **Empty index**: after three consecutive empty auto-rebuilds, auto refresh stops; check index sources and press `Alt+R`.

## 13. Command Execution

Type the command prefix (default `>`) in the search box:

```text
> ipconfig /all
> git status
> python -V
```

- Entry rule: only a **line-start prefix** enters the command source; once it matches, app/calculator/file results are all suppressed. The default prefix is `>`, configurable in Settings, but letters, digits, and whitespace are rejected.
- Output modes:
  - **Inline** (default): the command runs in the background and stdout / stderr come back line by line; click any line to copy, and stderr is shown in red.
  - **Terminal window**: runs in a separate terminal, for interactive programs (not yet on macOS — it errors explicitly; Terminal.app integration is v1.5).
- Press `Esc` while running to kill the child process immediately.
- Timeout defaults to 10 seconds (1–60), and also kills the process.
- Shells per platform: Windows offers PowerShell, PowerShell 7+, cmd, Git Bash, WSL, and Custom;
  macOS offers zsh, bash, fish, and Custom (default zsh). A settings file reused across platforms falls back to the platform default shell at load.
  - WSL accepts a distro name; empty means the default distro.
  - Custom requires an executable path and accepts an argument template (`{cmd}` is replaced by the command).
  - The "Check" button in Settings runs a real `echo` to verify the shell.
- Security: commands run with your current account; pipes, redirection, and environment variables depend on the chosen shell. Avoid echoing secrets in shared scripts.

Equivalent CLI:

```powershell
efto-cli run-command "ipconfig" --json
efto-cli run-command "ipconfig" --dry-run
```

### Translation window

Use fy, translate or 翻译 to open the editor. Commands with text and selected text translate immediately. OCR waits for confirmation. Choose automatic source detection or one of nine languages. Ctrl+Enter translates, Enter inserts a line break, and Copy translation requires clipboard permission.

## Application and official plugin updates

Windows x64 releases with a built-in update key offer **Settings → About → Check for updates**. Startup checks are optional and only notify you. Each managed plugin can update independently of the app. Modified copies, custom sources and revoked plugins are excluded.

Confirm each download and review any new permissions. Downloads accumulate across checks while their signed metadata and hashes still match. Restart now, apply on next launch or discard staged files. Portable and current-user NSIS installations keep their original format.

After confirmation, the same page offers rollback of the last transaction, including its plugins. Settings, history and plugin data are preserved. A missing or damaged backup blocks restoration.
