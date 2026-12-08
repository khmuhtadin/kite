---
name: site-google-calendar
description: Site knowledge for Google Calendar (calendar.google.com). Use when checking availability, reading agendas, or creating and editing events in Google Calendar inside Kite.
---

# Google Calendar

## URL patterns
- Account: `https://calendar.google.com/calendar/u/<N>/r` (N = account index, like Gmail).
- Views: `/calendar/u/0/r/day/2026/12/5`, `/r/week/2026/12/5`, `/r/month/2026/12/1`, `/r/agenda`.
- Search: `/calendar/u/0/r/search?q=<query>`.
- Agenda view is the best default for "what's coming up"; use day/week/month when the user asks about a layout.
- New event prefilled (opens the edit form, does not save):
  `https://calendar.google.com/calendar/render?action=TEMPLATE&text=<title>&dates=<start>/<end>&details=<desc>&location=<place>`
  - Same params on `/calendar/u/0/r/eventedit?text=...&dates=...` (no `action` needed).
  - Timed: `20261205T090000Z/20261205T100000Z` (UTC, trailing Z) or without Z for the calendar's local time.
  - All-day: `20261205/20261206` (end date is exclusive).
  - `ctz=<IANA zone>` sets the zone for times without Z.
  - `add=<a@x.com,b@y.com>` prefills guests (comma-separated).
  - `recur=RRULE:FREQ=WEEKLY;BYDAY=MO` for a repeating event (RFC 5545 rule).
  - `vcon=meet` adds a Google Meet link.
  - Prefer `/calendar/u/<N>/r/eventedit?...` so the event lands in the right account.

## Reading
- For a schedule, open the agenda or day view and use `text`; it lists time, title, location per event.
- Click an event chip ref to open its details popup; `text` then gives guests, description and links.
- Check the time zone shown in settings or in the event before converting times for the user.

## Creating and editing
- Prefer the TEMPLATE URL, then review the form, then click "Save".
- Saving an event with guests prompts "Send invitation emails?": that sends mail, so it needs the user's approval.
- Fields in the edit page have aria-labels like "Title", "Start date", "Start time", "End time", "Add guests", "Add location".
- Time fields are comboboxes: `fill` the text, then `press` Enter.
- Calendar swaps dialogs and side panes in place: snapshot again after opening an event or the edit pane.
- Shortcuts (if enabled): `t` today, `j`/`k` next/previous period, `c` create, `e` edit selected event.

## Pitfalls
- Multi-account: the event is created in the calendar of the account in the URL. Confirm which one.
- Recurring events ask "This event / This and following / All events" on edit or delete. Ask the user which.
- Deleting, declining, or sending invites needs approval in Kite.
- Class names are obfuscated; use aria-labels and visible text from the snapshot.
- Free/busy of other people only shows if they share it; do not guess availability.
