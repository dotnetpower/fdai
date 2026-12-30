---
title: "8. AI chat"
description: Ask about your operations in your own words and check the evidence behind the answer.
---

# 8. AI chat

In AI chat you ask about your operations the way you would ask a colleague. Answers come from the records that
FDAI collected, and the chat shows which records it used.

## Ask a question

1. Select **Chat** at the top, or press `Ctrl+J`.
2. Choose one of the **Suggested questions**, or type your own.
3. Press Enter to send, or `Shift+Enter` for a new line.

![A new chat with suggested questions](images/chat-new.en.webp)

To ask about the screen you are on, select **Ask about this view**. To ask about one item, select **Ask in chat**
in its detail panel. The content you were looking at goes along with the question.

## Good questions

Name the target and the period, and the answer becomes more precise.

| What you want to know | Example |
|-----------------------|---------|
| Urgent work | List the incidents to handle now, most severe first |
| Changes | Which network settings changed yesterday afternoon? |
| Number of resources | How many public IP addresses do we have? |
| How to fix it | How do I fix this Key Vault problem? |

When an Owner has [connected an outside tool](settings.md#connect-outside-tools) such as GitHub, name it in the question: "Find GitHub issues about the timeout". The chat only reads there. It can't write, comment, or close anything.

The input box can do more:

- Type `/` for a list of commands.
- Type `@` to ask a certain agent.
- Attach a file to ask about it.
- Choose **Automatic**, **Quick summary**, or **Deep analysis**. Automatic is right for most questions.

## Check the evidence

![An answer with its evidence](images/chat-answer.en.webp)

Before an important decision, check the evidence below the answer.

- **Answered from records**: the answer was made from real records.
- **Sources**: the records used for the answer. Open them for details.
- **Verified**: the answer passed the comparison with the records.

If the records do not contain something, the chat says that it does not know.

## Ask again and save

- **Edit and ask again**: changes your question and sends it again.
- **Copy and save**: copies the chat or saves it as a file.
- Search the chat list to find an earlier chat and continue it.

The chat is **Read-only**. It does not change a resource, even if you ask for it.

## Common problems

| Situation | What to check |
|-----------|---------------|
| The answer takes long | A question that reads Azure directly can take a few minutes. Ask about a smaller scope. |
| The answer misses the question | Add the resource name and the period, and ask again. |
| It says that the AI is not connected | See in **Settings > AI Models** whether a model is available. |

## Next steps

| To learn about | Read |
|----------------|------|
| Changing the length and format of answers | [Settings](settings.md) |
| Finding the original record | [Audit log](audit-log.md) |
