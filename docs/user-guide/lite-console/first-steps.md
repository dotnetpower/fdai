---
title: "1. First steps"
description: Sign in to the Lite Console, ask for a role, and learn the layout and common controls.
---

# 1. First steps

In this chapter you sign in to the Console and learn how the screens are arranged. You also learn the
search, the detail panel, and the help, which work the same way on every screen.

## Sign in

1. Open the Console address you received from your administrator.
2. Sign in with your company Microsoft account. Type your password only on the Microsoft sign-in page.
3. When you see the dashboard, you are signed in.

If you have no role yet, the Console tells you that you need one. Then follow these steps:

1. Choose a role on the **Request access** page. **Reader** is enough if you only need to look.
2. An administrator approves it in **Settings > Users & IAM > Access requests**.
3. The page checks for the approval every 15 seconds. After the approval, sign in again.

It can take a few minutes until an approved role works.

## The layout

![Dashboard with the menu on the left and the tool bar at the top](images/start-layout.en.webp)

| Place | What is there |
|-------|---------------|
| Left | The menu icons: Overview, Operations, Agents, Governance, and Evidence & Audit. The gear at the bottom opens Settings. |
| Top | Search, chat, notifications, language, light or dark display, and your account. |
| Title row | The screen name, the **?** help, the connection state, the scope selector, and **Ask about this view**. **Live** means that new records appear at once. |
| Bottom | Short notes on how to read the screens and on operations, one at a time. Select **Next** to move on. |

A value that was not collected is never filled with 0 or a sample number. It shows **Not collected** or
**Not measured**.

## Open a menu

Select an icon on the left to see the screens inside it. Then select the screen you want.

![The Operations menu, opened](images/start-menu.en.webp)

## Go straight to a place with search

If you know the name of a screen or a resource, search is the fastest way.

1. Press `Ctrl+K`, or `Cmd+K` on a Mac.
2. Type a part of the name.
3. Choose with the arrow keys and press Enter.

![The search box with suggested resources](images/start-search.en.webp)

## Read the detail panel

Select a row in a list to open a detail panel on the right. It looks alike on every screen.

- **Summary**: tells you what happened in one or two sentences.
- **Affected**: shows which resource or subscription it is about.
- **What to do now**: lists what the owner needs to do, or says that nothing needs to be done.
- **Details**: shows the values and times behind the result.
- **Trace details** or **References**: record numbers for a closer check. They are folded by default.
- **Ask in chat**: asks the AI about this item.

Press `Esc` to close the panel. Use the link button to copy the address and send it to a colleague.

## First tasks for an administrator

After a new installation, set things up in this order. [Settings](settings.md) explains each step.

1. Choose the subscriptions to watch in **Monitoring Scope**.
2. Give roles to your colleagues in **Users & IAM**.
3. Connect the places that receive alerts in **Integrations**.
4. Check the chat model in **AI Models**.
5. Look for missing connections in **System Diagnostics**.

## Common problems

| Situation | What to check |
|-----------|---------------|
| You were approved but still have no role | Wait a few minutes, sign out, and sign in again. |
| A number is empty or shows **Not collected** | Check the monitoring scope and the collection readiness. |
| You do not see another subscription | Change the subscription in the scope selector of the title row. |
| You do not know what a screen means | Select **?** next to the screen name. |

## Next steps

| To learn about | Read |
|----------------|------|
| What to look at every day | [Daily check](daily-check.md) |
| Setting the scope and people | [Settings](settings.md) |
