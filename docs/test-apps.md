# Apps and use cases to test Kilat on

Draft, 2026-12-30. The goal is a repeatable list of real-world tasks, scored the way `testenv/suite-apps.json` is
(a deterministic check per task, pass rate, steps, tokens). Priorities are proposals for Jian to change.

## Rules for every task
- A task is a sentence a user would say, a setup script, and a check that reads the result back (file, IMAP, API, DOM). No check, no task.
- Anything that sends, buys, posts or deletes must hit the consent gate; the check also asserts the gate fired.
- Accounts are throwaway, owned by Jian. Credentials never go in the repo or in chat: a logged-in session lives in the
  VM snapshot (`docs/vm-testing.md`), and the sign-in itself is done by Jian.
- Automating some services may break their terms (Gmail, LinkedIn, banking). Use own test accounts only, no scraping.

## Tier 1: offline, no account (build first, runs in the VM or container)
| App | Example tasks | Check |
|---|---|---|
| Calculator, Text Editor, Files, Settings, Firefox | the existing four | existing |
| LibreOffice Writer | write a memo with a heading and a bullet list, save as PDF | file contents |
| LibreOffice Calc | sum a column, make a chart, sort by a column | cell values via headless convert |
| LibreOffice Impress | add a slide with a title and an image | file contents |
| Thunderbird + local mail server (Mailpit or GreenMail) | find an email, reply, forward with an attachment, move to a folder | mail server API |
| VS Code or Gedit + terminal | create a file, run a script, fix a typo | file and exit code |
| GIMP or Inkscape | crop, resize, export PNG | image size |
| VLC, image viewer | open a file, change speed, take a screenshot | player state |

## Tier 2: self-hosted stand-ins for popular SaaS (reproducible, no accounts)
| Stand-in | Mimics | Example tasks |
|---|---|---|
| Roundcube + Mailpit | Outlook web, Gmail | triage inbox, compose, schedule send, create a rule |
| Nextcloud (Files, Calendar, Office) | Google Workspace, OneDrive | create an event with an invitee, share a file, edit a doc |
| Outline or AFFiNE | Notion | create a page with a table, link two pages, move to a workspace |
| Mattermost | Slack, Teams | post in a channel, reply in a thread, set status |
| Gitea | GitHub | open an issue, comment, create a branch and a PR |
| Planka | Trello, Jira, Linear | create a card, move columns, assign |
| Odoo or SuiteCRM | Salesforce, HubSpot | add a contact, log a call, create a quote |
| WordPress | CMS, e-commerce admin | publish a post, change a setting |

## Tier 3: real services, throwaway accounts, run by hand by Jian (smoke tests, a few tasks each)
Outlook web, Gmail, Google Docs and Sheets, Notion, Slack, GitHub, Trello, Canva, Zoom or Meet join, an online
shop that stops before paying, a travel site that stops before booking, a government or utility form up to the submit step.

## Tier 4: desktop apps needing licences or another OS (after the Windows and macOS slices)
Outlook, Word, Excel, Teams on Windows; Mail, Numbers, Keynote, Finder on macOS; Photoshop, Figma desktop, SAP GUI,
a legacy line-of-business app.

## Stress cases (find the limits, expected to fail at first)
Drag and drop between windows, right-click menus, hover tooltips, canvas apps (Figma, Miro, maps), PDF forms,
multi-monitor, HiDPI, a dark theme, a non-English UI, a slow or flaky page, a popup in the way, a CAPTCHA
(out of scope, must stop and ask), a remote desktop inside a window.

## Cross-app workflows (what mainstream users actually ask for)
- Copy a table from a web page into a spreadsheet and email it to someone.
- Read an invoice PDF, enter its fields into a form.
- Find a meeting time in the calendar, create the event, post the link in chat.
- Organise a Downloads folder by file type.
- Research a topic in the browser and write a short summary into a document.
- Change a system setting the user can describe but not locate.

## Open questions for Jian
1. Which apps do the first mainstream users live in: Microsoft 365, Google Workspace, or both?
2. Is it OK to start with the stand-ins (Tier 2) and run Tier 3 by hand once a month?
3. Do you have a Microsoft 365 licence for the Windows VM (Tier 4), or should we use only free apps there?
