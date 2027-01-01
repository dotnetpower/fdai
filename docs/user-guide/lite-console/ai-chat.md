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
- Type `#` and part of a name to choose a resource. The answer is about the one you choose, also when another resource
  has the same name. You can choose up to five.
- Attach a file to ask about it.
- Choose **Automatic**, **Quick summary**, or **Deep analysis**. Automatic is right for most questions.

## Check the evidence

![An answer with its evidence](images/chat-answer.en.webp)

Before an important decision, check the evidence below the answer.

- **Answered from records**: the answer was made from real records.
- **Sources**: the records used for the answer. Open them for details.
- **Verified**: the answer passed the comparison with the records.
- **Chart**: measured values over time. Open **Show as a table** to read each value.

If the records do not contain something, the chat says that it does not know.

## Find out why something cannot connect

Name both places and the port, for example "Why can vm-app not reach the database on port 5432?". A place can be a
resource, a subnet, an IP address, or the Internet.

The answer follows the connection step by step: power, security rules on the way out and in, the route, peering, and
the DNS name of a private endpoint. It names the step and the rule that blocks. FDAI works this out from the settings
in Azure and sends no test traffic, so it does not know whether an application listens on that port. A drawing below
the answer shows each step, with the blocked one in red.

## Look for the cause of a failure

| What you want to know | Example |
|-----------------------|---------|
| Which server behind a gateway or load balancer is unhealthy | Which servers behind agw-shop are unhealthy, and why? |
| Whether errors began after a release | Did the errors of app-orders begin after a release? |
| Why a VM does not start | vm-batch does not start. What does its last boot record say? |
| What a change did | Compare the errors, response time and cost of app-orders before and after 14:00 yesterday. |

The boot record needs boot diagnostics on the VM. An answer that puts a release next to the start of errors shows the
order of events, and that alone does not prove the cause.

## Ask again and save

- **Edit and ask again**: changes your question and sends it again.
- **Copy and save**: copies the chat or saves it as a file.
- Search the chat list to find an earlier chat and continue it.

The chat is **Read-only**. It does not change a resource, even if you ask for it.

## Repeat a question regularly

Under **Regular checks**, above the list of conversations, FDAI asks the same question again at a time
you set. You can also write it in the chat, for example *"Every weekday at 9, tell me whether a backup
failed"*, and confirm the form that appears.

1. Choose a ready-made check, such as **Morning summary**, or **Write your own**.
2. Set how often it runs and at what time. Decide whether you want to hear about every result or only
   about one that differs from the last. FDAI compares the records it read, so other wording is no
   difference.
3. Select **Create**. **Run now** shows at once what the answer looks like.

All answers of one check are in one conversation. New results appear in the inbox behind the bell.
A check can end on a day or after a number of runs. It only reads, with the least role. FDAI also stops
it when the person who made it may no longer use FDAI or has not opened it for 60 days. One person can
have up to 10 checks.

## When a role is missing

When Azure refuses a read, a card below the answer names the account, the role and the place. Choose one:

- **Read once with my rights:** Sign in to Azure with the account that you use in the Console. FDAI reads what was
  refused once more for this question only, and does not store your sign-in. The next question asks again.
- **Give the role:** FDAI can read it from then on. You need the right to assign roles there, for example as Owner.
- **Copy the command:** Send it to the person who may assign roles there.

Some reads need a role that could also change things, so FDAI does not get it. You can only read them once with your own
rights:

- **Network Contributor:** the verdict of Azure Network Watcher on a connection, and why a server behind an
  Application Gateway is unhealthy.
- **Virtual Machine Contributor:** the boot record of a VM.

Azure usually needs some minutes to apply a new role. Then select **Ask again**.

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
