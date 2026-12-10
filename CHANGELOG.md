# Changelog

Airobot uses [semantic versioning](https://semver.org). The server, the web
app and the desktop app share one version number. A release is tagged
`v<version>`; it carries the desktop installers and publishes the server image
`ghcr.io/azavibe/airobot:<version>`.

## Unreleased


### Added
- **Notifications on your phone and by email.** When a bot needs your OK
  (a change to a record, an improvement, a server job), asks you something,
  or a job is stuck or failed, you are told on each phone or computer where
  you turned on Settings → Account → Notifications, and tapping it opens
  that approval or chat. What is still waiting a few minutes later comes by
  email too, in one message at most every 15 minutes (it can be turned off
  there). The sender can be its own address (`NOTIFY_FROM`).
- **Airobot for Android**: the app full screen with its own icon and
  notifications, built by GitHub Actions with every release. Airobot can
  also be installed from Chrome (Install app / Add to Home screen). It opens
  with a splash screen, and a long press on its icon goes straight to Chat,
  Approvals, Apps or Settings.
- **Improve the team** (the office's menu, or the Bots page): the
  Architect looks at how the office worked (what you corrected, what you
  turned down, how the bots' jobs ended, and each bot's character) and
  proposes at most three changes, each a rule for one bot and why. Each
  waits in Approvals; only what you approve is added to that bot's
  character. It replaces the workflows' "Improve".
- **Schedule**, beside Apps and Approvals: a month calendar of what the
  office's bots will do (their repeating jobs and tasks set for a date).
  Pick a day to see its tasks, or add one: what to do, which bot, the time,
  and whether it repeats (only that day, every day, every week on that
  weekday, every month on that date). The bot picks it up at that time in
  its room, as one of its jobs, and a one-time task is done after.
- Apps are cards. The Apps page and the Apps tab beside the chat show each
  app as a card with its own coloured icon and how many records it holds;
  a card opens the app, and the arrow goes back to all apps. Right-click a
  card (or its "⋯") to change its icon (40 icons, or any emoji) and colour,
  to export its records as a CSV file, or to import a CSV file.
- Contacts is one of the apps: its card opens the office's contacts, and
  it left the sidebar.
- Import from another CRM: a CSV file exported from HubSpot, Pipedrive,
  Zoho or a spreadsheet goes into any app or into Contacts. Columns are
  matched by name ("First name" and "Last name", "E-mail", "Deal amount",
  "Lead status"…) and others are kept under their own names; rows already
  there are skipped, so importing twice adds nothing. Setting up a new
  office can bring your customers from a CSV file too.
- The desktop app updates itself. When a new version is out, the title bar
  says **Updates available**; one click downloads it inside the app with a
  progress bar, installs it without questions and restarts Airobot. (Needs
  the update signing key in the release workflow's secrets; see
  `deploy/README.md`. Install the first such release by hand once.)
- `OWNER_EMAILS` on the server names the platform's owners: always its
  admins, and never limited by credits (what they spend is still recorded).
- Try everything without an account. The first time someone who isn't
  signed in makes something (an office, a bot, an app, a
  contact), they get a guest office: no email, everything works except AI
  (bots start once the account exists) and outside connections. Signing up
  keeps all of it, even when the email link opens in another browser; an
  email that already has an account gets the guest's office added to it.
  Unclaimed guest offices are removed after 30 days. Pages for visitors now
  start the work right away ("Set up your team", "Add your first contact"), and a slim line says how long the guest office is
  kept, with the way to keep it.
- `airobot sign-in-link you@example.com` on the server prints a one-time
  sign-in link, for the first sign-in before mail is set up.
- Airo leads the conversation. It asks what to take off your plate, what
  kind of business it is and how busy, each with replies you tap, then
  offers to set up your office right there in the chat: the bot and app for
  that job, ready to look around, no email needed. Taps and the answers it
  asks for are handled without AI; only questions it can't place go to AI.
  Without AI, it offers to pass the question to a person. An email left for
  a person becomes a contact in the front desk office.
- Airo has a face. It greets you in the middle of the page, looks at the
  message bar while you type, thinks while it answers, talks while it reads
  aloud and smiles when your office is ready.
- Drag files onto the chat (or paste them into the message bar): they wait
  as chips above it, and when you send, they're added to the office's
  documents, so your bots can read them, and the message says what was
  attached. PDF, Word (.docx), text, Markdown, CSV and HTML files, up to
  8 MB each and five per message. Pictures can't be read yet, and the chat
  says so.

### Fixed
- **New record** on an app's chart view opened a form named after the chart
  with only a Name field. It now opens the app's own form, titled "New
  record".
- Charts in apps keep readable labels on a phone (they used to shrink with
  the chart), and every bar of a stage chart keeps its label.
- Escape closes the phone's rooms drawer.
- Sync with a desktop app checks a room or session that already exists
  under the same id belongs to the account before it accepts messages for
  it; a linked computer could otherwise add messages to someone else's room
  whose id it knew.
- A room's older messages can be reached again: the chat loads the newest
  50 and **Load earlier** brings 50 more each time, keeping your place,
  instead of stopping at the newest 500.
- An office made before signing in to an account you already had could be
  seen but not stopped, renamed or deleted ("forbidden"): it stayed in the
  guest's name. It is now yours to run like your own offices.
- Turning on notifications on a phone never finished: it waited for a
  service worker the app never registered.
- The desktop window remembers how it was when you closed it: its size,
  where it was (if that screen is still there) and whether it was
  maximized. Opening it again from the tray puts it back the same.
- Dictation: while it listens, the mic turns into a red square (stop), and
  a send button next to it stops and sends what you said in one tap.
- The bar shown while a reply is read aloud follows the theme's accent
  colour (a clear blue where the accent is white, as in Obsidian), and its
  stop button is just a red square.
- The AI voice is one list with a radio for each choice: Off, System voice,
  Light voice and Natural voice. Choosing a voice that isn't downloaded
  starts the download. The browser recognizer is a row too. The chosen
  voice is loaded in the background a few seconds after start, so the first
  reply doesn't wait for "getting the voice ready".
- Approvals has a simple checklist icon.
- Voice models are simpler: a downloaded model shows **Ready** (no Load and
  Unload buttons; it loads itself when used), and the app asks the browser
  to keep downloads so they aren't fetched again. **Unload model** (was
  "Keep models in memory") moved to the bottom of Voice, next to its
  choices, from **Immediately** to **Never**. "Local neural voice" is
  **Natural voice**.
- Saving your OpenRouter key in Settings → Account said "invalid form body"
  and saved nothing. It now saves (encrypted), is used by all your bots,
  and saving again replaces it.
- Voice models are simpler: a downloaded model shows **Ready** (no Load and
  Unload buttons; it loads itself when used), and the app asks the browser
  to keep downloads so they aren't fetched again. **Unload model** (was
  "Keep models in memory") moved to the bottom of Voice, next to its
  choices, from **Immediately** to **Never**. "Local neural voice" is
  **Natural voice**.
- Saving your OpenRouter key in Settings → Account said "invalid form body"
  and saved nothing. It now saves (encrypted), is used by all your bots,
  and saving again replaces it.

### Changed
- **Phones get a tidier layout on every page.** An app's header is two
  rows: the title with **⋯** (Design, Add app, Reset layout, Archive,
  Delete) and a round **+** for New record, then the views on one line
  that scrolls. Its numbers sit two per row, Ask the team is one line, a
  board shows one stage at a time, and a table is a list of rows with the
  amount and stage on the right. The Apps page shows two columns of tiles.
  Contacts puts its imports and export in **⋯**, Settings tabs scroll on
  one line, the chat header shortens so the office's name fits, a bot's
  settings fill the page, and the Schedule opens from the message bar's
  menu.
- **Sessions, on the server.** Every message in an office's chats now
  belongs to a session: a bot's job, a scheduled run, an approval, or a
  chat, which ends after three quiet hours. A bot answering in a session
  reads that session's messages, not the room's last 20, so a job's context
  no longer mixes with other talk. Each room's messages so far are one
  finished session, "Earlier messages". Notifications about a bot's message
  open its session. API: `GET /threads/:id/sessions`,
  `GET /sessions/:id/notes`, `POST /sessions/:id/read`,
  `GET /threads/:id/away`.
- **The office chat is a list of sessions**, like a list of pull requests,
  in the middle of the chat panel (everything around it stays). One
  **Filter** menu picks what to show (Open, Needs you, Working, Failed,
  Done, All, each with a count) and which bot; a line says what happened
  while you were away ("2 need you · 5 finished · 1 failed") with **Mark
  seen**. Each row shows the title, your unread count, who is on it, what
  it is doing and when, and its message count; **Show older sessions**
  loads more, and the list updates live. Writing on the list starts a new
  session and opens it; an open session has its own header (back, title,
  state, search in the session), shows the approval it waits on, and keeps
  what you read on the server, so it carries over to your other devices.
- **Sessions sync between the desktop app and Airobot Cloud.** A linked
  computer and the cloud now send each message with its session, and the
  sessions themselves: each side shows the other's sessions in the list,
  with their messages, state and title, and an answer written on either
  side lands in the same session. The other side keeps a copy that only
  sync changes and nothing there runs. Messages that synced before this
  are placed in their sessions on the next sync, and a message from a
  desktop app that predates sessions joins a session in the cloud.
- **The chat opens where you left off.** A room opens at once on its first
  new message (under a "New" line) or on its newest one, instead of
  scrolling through the whole history; only messages that arrive while you
  read scroll smoothly. Messages are split by day (Today, Yesterday, then the
  date), and a run of three or more short steps from one bot folds into one
  line ("Ada did 6 things · …") that opens with Show.
- Bot rooms under each office in the sidebar are sorted A–Z.
- Emails look like Airobot: the sign-in email, notifications, invitations
  and document notices come with the logo, a clear button and a plain-text
  version, and the sign-in email is titled "Sign in to Airobot".
- Light themes: status colours (waiting, errors, done) are dark enough to
  read, everywhere. Approvals look the same in every theme: black and white
  badges and cards, no yellow.
- An app with a change waiting for your OK shows the count on its icon. The
  message bar no longer shows approvals (a dot, a count, a "waiting
  approval" pill).
- With the sidebar shrunk to icons, the bar across the top hides the logo
  and name, so New office, Search and the toggle fit over the narrow sidebar.
- An app opened beside the chat looks like it does on the Apps page (its
  numbers, views, tables, charts), fitted to the panel: a board shows as
  many stages as fit, two or three beside the chat and the whole board when
  the panel is wide.
- A task set for a date on the Schedule is an office task of its bot: it
  shows in that bot's work as scheduled from the start, runs at its time,
  and ends there with its outcome. Each bot can have 30 waiting.
- The bar across the top is on phones too, with a menu button that opens
  the sidebar; pages no longer have their own menu button.
- One bar across the top, the same on the web and in the desktop app: the
  logo, **New office** (+), **Search** and the sidebar toggle over the
  sidebar, and Approvals (with how many wait) on the right. The sidebar
  keeps Apps, Bots, Contacts and your offices; on a phone its menu still
  has New office, Search and Approvals.
- Editing an office opens as a page in the main area, not a pop-up, and an
  office's "bots" button opens the Bots page.
- The chat header is shorter, so Stop always fits: the office's spend reads
  like "0 cr/mo".
- The Approvals tab shows how many wait in a coloured badge.
- The chat and the apps can trade places: drag a panel's grip (the small
  bar at its top edge) onto the other, or click it, and the apps sit in the
  middle with the chat at the side. The panel on the right has a handle on
  the seam that folds it into a slim rail and back, so the other one fills
  the space without opening another page. The left sidebar stays where it
  is, and the choice is remembered on this device.
- Cards inside apps (leads, metrics, charts) are raised off a darker lane,
  with a clear edge and shadow, so each one reads on its own instead of
  blending into the panel.
- A bot's reply has small icons under it, not a menu on top: copy, read
  aloud, and **⋯** with **Give feedback…** and **Delete message**.
  Feedback isn't a thumb up or down: say what was wrong (and what would be
  better), and your office's bots read it as a lesson (shown in the
  office's Memory, where you can remove it).
- In a bot's room, the AI it answers with shows in small type under the
  room's name (an office's room shows no model).
- The server updates itself: `deploy/update.sh --nightly` (turned on by
  install.sh) checks every night, and only when there's a new release backs
  up the database and restarts on it. `AIROBOT_VERSION=latest` stays as it
  is; nothing to edit for a release.
- A release tag written loosely (`v.0.9.0`, `V0.9.0`, `0.9.0`) builds and
  publishes like `v0.9.0`, and the installers go to that release.
- The desktop app no longer pretends to be signed in as "@you": until it
  signs in to Airobot Cloud it shows **Guest**, with one button to sign in
  (or create an account) in the browser and keep this computer's offices in
  sync with the web. Once linked it shows your cloud handle. There's no
  Sign out on the desktop, since there's nothing to sign out of.
- Settings → Admin is now **Settings → Platform**, and admins are shown as
  **Owner**.
- Airo answers with `deepseek/deepseek-v4.1-flash-1017` unless another
  model is set in Settings → Platform → Front desk.
- Airo is on from the start, answering from the starter facts until the
  admin chooses an office for it.
- Appearance saves itself as you change it; no Save button. Reset to
  default is still there.
- Settings shows the same tabs to everyone: Account (the way to sign up or
  in, when not signed in), Appearance, Voice and Connections. The account
  row at the bottom of the sidebar is the same for guests, and opens it.
- The menu has an Airo entry for visitors and guests, so the chat with
  Airo is always one tap away.
- The dashboard's footer tells visitors and guests that bots work with an
  account, instead of showing an empty credit balance.

### Removed
- **Workflows are gone.** An office and its bots are the workflow: bots add
  and move records in the apps, ask before risky changes (approvals), and
  run recurring jobs. Workflow steps only produced text and could not touch
  the apps, so the Workflows page, playbooks, runs, the public playbook
  templates and the "Improve" button are removed, and new offices no
  longer start with two sample workflows. The old public feed, posts,
  profiles and follows built on them go too. Outside agents pick up the
  office's tasks (`/agent/tasks/poll`) instead of workflow steps.

## 0.8.2 — 2026-11-29

### Added
- **Airo, the front desk.** People who aren't signed in can chat with Airo,
  a sales bot that answers from an office the platform admin chooses (its
  profile and documents), with the server's AI key. Airo asks what the
  business does, says honestly whether Airobot fits, and shows a Get
  started card when it does; after sign-up, office setup opens already
  filled in from the chat. Every conversation shows in that office's
  Website room, and a handover request is posted in its office chat.
  Settings → Admin → Front desk switches it on and shows the funnel (visit,
  chat, Get started, sign-up, office, first task), credits per sign-up and
  every conversation with its ratings. Limits come before any AI call: 20
  messages per visitor a day, per-address limits and a daily credit cap
  (all adjustable). Chats are kept for 90 days; only a keyed hash of a
  visitor's address is stored.
- Front desk insights: each morning Airo posts the last day in the office
  chat (visitors, chats, sign-ups, handovers, credits), what visitors asked
  for and what held them back, and the questions it couldn't answer, with a
  button to its facts. Visitors are asked one optional question once
  ("what would make Airobot useful for you?"), never as a pop-up, and
  people who signed up from a chat are asked what almost stopped them. The
  answers show on the Front desk admin page.
- A light voice: tiny-voca, a small English voice (about 8 MB, downloaded
  once, made in the browser). Choose it in Settings → Voice → Speak
  replies. Visitors can have Airo's replies read aloud with the speaker
  button in its chat; pages in other languages use the system's voice.

### Changed
- Visitors who aren't signed in can try the app instead of hitting "Sign in"
  everywhere. The chat explains what the bots do and offers example
  requests to tap. Approvals, Bots, Contacts and Workflows each show what
  the page is for, with a marked example. Anything a visitor writes is kept
  through sign-up and waits in the message box once they're in.
- Sign-in says "Get started" for new people; the email link still creates the
  account. The sign-in screen is now translated.

### Fixed
- On phones the message box could sit behind the browser's address bar;
  the app now fits the visible screen.

## 0.8.1 — 2026-11-28

### Changed
- Phones and computers show the same design. Every page (Approvals, Apps,
  Bots, Contacts, Workflows, Settings) has the same header, and on a phone a
  menu button at its left opens the full sidebar, as does one in the chat.
  Header buttons fit on a phone screen: secondary ones show only their icon,
  and the chat's credits and Stop buttons get shorter. Settings tabs wrap
  instead of being cut off.

## 0.8.0 — 2026-11-28

### Security
- A board's page no longer lists the runs of other people's private
  workflows.
- A bot's key can no longer use admin pages, invite people to an office,
  change roles, or connect Telegram, Slack or a phone number: those need
  the signed-in person.
- One email address gets at most 5 sign-in links an hour, and an office can
  send at most 20 invites an hour, so neither can be used to flood an inbox.
- PDFs from a linked Google Drive folder are read off the server's main
  threads with a time limit, so a broken or hostile file can't stall the
  server or stop background work.
- Website pages and webhooks refuse more reserved network addresses
  (benchmarking, reserved and NAT64 ranges).
- The redirect after adding an agent never follows the browser's Referer.
- Updated lettre (email), cookie and url for published security fixes.

### Performance
- The app's first download is about a third smaller: Approvals, Bots,
  Workflows, Contacts, Settings, setup and the office and bot settings load
  when first opened, and are fetched in the background once the page is idle
  so opening them doesn't wait.
- The app's files are kept by the browser until a new version replaces them,
  so a return visit downloads them again only after an update, and loading
  them no longer counts against the per-address request limit.
- Approvals and the task list load with a fixed number of database queries
  instead of one or two per card (88 down to 8 for 40 approvals).

### Added
- **Run Airobot on your own server** in one command
  (`deploy/install.sh`, see `deploy/README.md`), or by hand with `deploy/`: a Compose file that
  pulls the published image (nothing is built on the server) with PostgreSQL
  and Caddy for automatic HTTPS, an example `.env`, and a guide covering DNS,
  setup, updates and backups.
- **Sync the desktop app with Airobot Cloud** (issue #28): Settings → Account
  → Sync with Airobot Cloud on the desktop, then **Allow** in the cloud's
  Settings. Offices, rooms, messages, bots, apps and records, contacts,
  memory and documents stay the same on your computer and in the cloud
  (and so on your phone), every minute or with **Sync now**. The newest
  edit wins, messages are only ever added, and your AI tool settings and
  keys never leave the computer. The cloud runs the morning plan and
  reports while the computer is linked. Linked computers are listed, and
  can be removed, in the cloud's Settings → Account.
- **WhatsApp for an office**, on Meta's official WhatsApp Business Cloud API:
  Edit office → Channels → WhatsApp. Customers write to your business
  number and a Receptionist bot answers them in your office's language,
  books appointments and takes leads into your apps, adds them to Contacts,
  and hands over to you when they ask. Every conversation shows in the
  office's WhatsApp room, where you can answer a customer yourself by
  starting with their number (`+15551234567 See you at 3!`), or turn the
  bot off and answer everyone yourself. Needs Airobot on a server Meta can
  reach (not the desktop app).
- **Check for updates** in the desktop app: it checks at start and every 6
  hours, and when a new version is out a green "Update to x.y.z" button
  appears in the title bar and in Settings → Account. It downloads the
  installer for your computer.
- Website pages in an office's Documents are read again every week (or now,
  with Re-read now). If a page can't be read, your bots keep the last copy
  and you're told once, by email and in the office chat.
- Mark a document outdated, from a bot's answer that cites it or in
  Documents: bots stop answering from it until you mark it current.
- Link a Google Drive folder in Documents: its Docs, Sheets, Slides, PDFs,
  Word and text files become documents and are kept in step every day.
  Connect Google with the new "Drive (read only)" option first.
- **A language per office**: Edit office → Profile → "Language the bots
  write to customers in". Posts, emails, quotes and replies to customers are
  written in it; bots still answer you in the language you write in.
- **The app in your language**: Spanish, French, German, Brazilian Portuguese
  and Russian, in Settings → Appearance → Language. Automatic follows your
  browser or computer; a choice is kept on your account for every device.
  The sidebar, message bar, chat, Apps panel, search, approvals and
  settings are translated so far; other screens follow.
- **Invite your team to an office**: Edit office → Team. Invite someone by
  email as a member (works with the bots and approves their work) or a
  viewer (sees the chats, apps and approvals). They open the link, sign in
  with that email and the office appears in their sidebar. Change roles,
  remove people or revoke an invite there; teammates can leave. Bots answer
  on the owner's account whoever writes to them, and the owner's own
  Assistant stays private.
- In an office with a team, bots don't show the owner's own Gmail or
  Calendar in chats the team can read. When a question needs them, the bot
  asks, and only the owner can allow it for that answer.
- **Talk to your office from Telegram**: Edit office → Channels. Make a bot
  with @BotFather, paste its token, and open the link on your phone. Write
  to it to talk to the office's group chat; the bots' answers and the
  morning plan come back there, and approvals arrive with Approve and
  Reject buttons. Works in the desktop app too (no public address needed).
- **…and from Slack** (on a server): Edit office → Channels → Slack shows a
  manifest to create the Slack app from; install it, paste its token and
  signing secret, and send it the code. Your direct messages to it reach the
  office, and approvals come with buttons.
- **A phone receptionist** (on a server): Edit office → Channels → Phone.
  Connect a Twilio number and a Receptionist bot answers it in the office's
  language, books appointments and takes messages into your apps, and puts
  callers through to you when they ask (or press 0). Calls show live in a
  Phone calls room, and the office chat gets a line when each call ends.

### Fixed
- The phone receptionist no longer reads out the "Added 1 to Appointments"
  note meant for the office.
- A workflow step's result sent twice (an agent retrying after a timeout)
  no longer posts a second result or moves the run on twice.
- With more than one office, the task list could show the tasks of an office
  other than your first one.
- Approvals from every office now show in Approvals, not only the first
  office's, and approval cards show what the bot asks to do again.

## 0.7.1 — 2026-11-23

### Added
- **System appearance**: Settings → Appearance → Mode now has Dark, Light
  and System; System follows your computer or phone and switches live.
- While a reply is read aloud, a bar above the message box shows which bot
  is speaking and where, with Stop. Only one voice plays at a time;
  messages wait their turn.
- The left sidebar can shrink to icons (the button beside New office, or in
  the desktop app's title bar).
- The desktop app's title bar has an Approvals button with the number
  waiting.
- The menu in the message bar is back, on every screen: Approvals, Goal &
  milestones, Memory and Documents (and the rooms on phones).
- The Bots page works like Workflows: bot cards on the left (with search,
  New bot and right-click), the chosen bot's settings on the right in the
  page instead of a dialog. Bot settings opened anywhere land here.
- Workflow cards show the steps, version, runs and a success bar.
- New office opens in the main area as a chat with the Architect instead of
  a dialog: answer in the message bar (name, what the business does, what
  the bots should do) and it creates the office; the full form is right
  below.

### Fixed
- Dictation no longer stops at the first pause: click the mic to start and
  click it again (or send) to stop.
- The app no longer freezes while a local voice model loads or works:
  Kokoro, Whisper, Moonshine and Parakeet now run in the background.
- The voice Test button works again (it failed with "The play request was
  interrupted by a call to pause()").
- Search names rooms the way the sidebar does ("Finance Manager", not
  "finance-ops").
- The app picker in Apps no longer opens underneath the post cards.
- The "AI Video & Social Studio" app is now called "Social Studio".
- Removed the right panel's "AI on this computer" footer in the desktop app;
  it led nowhere.
- Dialogs no longer run off the top of the screen on small windows; they
  scroll as a whole.

## 0.7.0 — 2026-11-22

### Added
- **Edit office**: one dialog (office ⋯ or right-click) for the office's name,
  what the business is, its website, this month's focus and the daily plan.
- Archive and delete for rooms, bots, apps, app records and single messages.
  Archived rooms and apps wait under "Archived" until restored. Everything is
  a soft delete; nothing is erased.
- Right-click menus on offices, rooms and messages. The desktop app no longer
  shows the webview's Back / Reload / Save as menu.
- **Office memory**: facts every bot in the office (or one bot) always knows,
  managed under Edit office → Memory. A bot saves a fact by itself and says
  "Remembered: …" in the chat, with Undo.
- **Goal** and **About the business** for each office; every bot works from
  them.
- Rooms share context: each bot sees the latest messages from the office's
  other rooms, and the lessons learned from your approval decisions.
- **Contacts**: one record per customer, in the sidebar. Leads, invoices,
  bookings and tickets that name someone link to their contact (by email,
  phone or name), shown on the contact's timeline; bots add contacts but
  never change them. Facts about a contact reach a bot only when the
  conversation names that contact. Stripe customers import without
  duplicates. Marketing-email consent is kept per contact.
- **Per-bot access**: each bot sees and fills only its own apps and reads
  only its own connected tools: the Finance Manager sees invoices and Stripe,
  the Store Manager sees Shopify, the Sales Lead sees leads and Gmail. Change
  it in the bot's settings under "What it can use". Bots read fresh data from
  their tools before they answer; anything they send stays a draft.
- **Faster, more honest setup**: pick your business model (local service,
  agency, e-commerce, solo) to pre-select the right areas; areas and tools
  are checkboxes; Google Workspace, Stripe, Shopify and QuickBooks/Xero
  (through a webhook) are offered, with Microsoft 365 marked as planned.
  The team no longer fills your apps with made-up examples: bots add only
  real records or ask you for the first one, and the Architect asks a few
  questions whose answers go into "About the business".
- **Projects, Quotes and Reviews apps**: Projects & Tasks (with a new
  Project Manager bot), Quotes & Proposals and Reviews & Reputation, each
  with a board, a table, a chart and one-tap jobs. An approved quote turns
  into an invoice or a project in one click. Sending a quote, asking for a
  review or posting a reply always waits for your OK, even from a Trusted
  bot.
- **Live record cards in chat**: when a bot adds or changes a lead, invoice,
  booking or ticket, its message shows the record as a card that stays up to
  date, with its contact, key fields and a link into the app. A deleted
  record says so. A change from an Ask first bot waits on its card with
  Approve, Edit and Reject; a Trusted bot's applies at once.
- **Recurring jobs from chat**: ask a bot "every Monday at 9, list overdue
  invoices" and it sets the schedule; it runs as one of its jobs, in your
  time. Manage them in the bot's settings.
- **Permission modes per bot**: Ask first (the default) means a schedule a
  bot sets waits for your Start; Trusted starts it at once. Anything sent
  outside still needs your approval.
- **Goals that move**: set the office's goal under Edit office → Goal, and
  the Architect proposes measurable milestones for you to keep (or add your
  own, with dates). Every bot works toward the open ones. Turn on check-ins
  (daily, weekly or monthly) to hear how it's going, and get a weekly report
  card every Monday, counted from your records, jobs and spend, using no AI
  credits.
- **Honest outcomes**: when a bot is handed a job, it ends by saying how it
  went: done, nothing to do, blocked (and what it needs) or needs your OK.
  Failed jobs say so too. Each bot's settings list its recent work with
  these outcomes and what each job cost.
- **App charts and quick actions**: apps get a chart view (pipeline value by
  stage, invoiced by month, tickets by stage, bookings by month) with a
  table view, and one-tap "Ask the team" buttons such as "Find new leads"
  or "Chase overdue invoices" that send the job to the office chat.
- **Monthly spending caps**: set a hard cap on included AI credits for an
  office (Edit office) and for any bot (its settings). A call that would go
  past a cap is never made; the office's morning plan and queued tasks wait
  until the 1st or until you raise the cap, and the office chat says so once.
  The office header shows "spent / cap this month", and each bot's settings
  show what it spent, with a 30-day chart.
- **Documents**: give the office's bots your price list, FAQ, policies or
  website pages under Edit office → Documents (PDF, Word, text, Markdown,
  CSV, pasted text or a page address). Bots are shown the passages that fit
  the conversation and say which document they used. Search your documents
  from the same tab. A bot can be told to answer only from documents, so it
  says "I don't know" instead of guessing.

### Changed
- Each screen has one place in the navigation: the sidebar. The chat
  composer no longer repeats the Chat, Approvals, Apps, Bots and Workflows
  icons; on phones its menu button opens the sidebar.
- Rooms no longer show `#`. A room with one bot is shown as that bot, with
  its avatar and name, and its menu acts on the bot (Bot settings, Rename bot,
  Archive, Delete bot). The chat header shows the bot's avatar.
- A deleted Assistant is not recreated at the next sign-in.
- A new office with no AI connected opens on one note from the Architect,
  "Connect an AI to wake up your team", with a button to Settings → Account,
  instead of the same warning from every bot. Each bot keeps its "Needs AI"
  badge.

### Fixed
- The agent skill and the Connect page now point at the real helper script,
  `skills/airobot/scripts/airobot_cli.py` (they named a file that does not
  exist, so an agent's first command failed).
- The credits footer under an office's apps no longer shows the internal plan
  id (for example `SMB_PRO_399`).
- The Connect, feed and Run pages name the command-line tool by its real name,
  `airobot-cli` (they said `air-cli`, which does not exist).
- A room with more than 500 messages reloads with its newest 500 in the web
  app (it loaded the first 500, so recent messages went missing after a
  reload).

## 0.6.0 — first open-source release

Airobot is now open source under the GNU AGPL-3.0.

### What's included
- **Offices** with rooms and bots, set up by business area (sales,
  marketing, finance, support, bookings, store) or blank.
- **Office group chat.** The Architect reads every message and hands it to
  the right bot or answers itself; `@name` goes straight to one bot. Bot
  messages are formatted, carry one-tap buttons, and each question gets its
  own answer box.
- **A team that starts on its own.** After setup each bot posts a first-week
  plan and starts its first task; with a website, the Architect reads it
  first. A daily plan hands up to three tasks to the bots each morning.
- **Apps per office:** Kanban boards and tables for leads, appointments,
  tickets, invoices and posts. Bots fill them for the business they work for.
- **Approvals** for risky actions, and **Run / Stop** for each office.
- **Web access for bots** with a daily allowance (`WEB_RUNS_PER_DAY`).
- **Connections** to Google, Stripe, Shopify and webhooks. Stripe and Shopify
  connect with a key; Google with one click in the desktop app, or with an
  OAuth client pasted once in Settings.
- **Desktop app** for macOS and Windows that runs everything on your own
  computer with a built-in database and the AI tools you already have
  (Claude Code, Codex, OpenCode, Gemini CLI or Ollama).
- **Search** (Ctrl/Cmd+K), a Settings page, voice dictation and spoken
  replies.
- **Outside agents** join with a device-code sign-in through `airobot-cli`
  or the skill in `skills/airobot`.

### Changed
- Release tags are now `v<version>` (were `desktop-v<version>`).
- The default Airobot Cloud address is `https://airo-bot.com`.
- `docker compose up` publishes the app on `127.0.0.1:${APP_PORT:-8080}`.
