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
Some tools ask you first: the chat shows what it would send, and sends it only when you choose **Send it this once**.

When an Owner has connected a code repository under **Code repositories** and left reading the code on, ask for the cause
of a fault: "Why does the order API return 500 since yesterday?" The chat looks up the code and its latest changes and
names the file and line. It reads only. Passwords and keys written in the code are hidden. For a repository on GitHub,
the firewall must allow `api.github.com` and `codeload.github.com`.
Ask also what was deployed: "Which pipelines ran shortly before the errors began?" The chat lists the runs of GitHub
Actions, GitLab, or Azure Pipelines with their result, person and commit, and names the step that failed. The saved
token then needs the right to read pipelines.

The input box can do more:

- Type `/` for a list of commands.
- Type `@` to ask a certain agent.
- Type `#` and part of a name to choose a resource. The answer is about the one you choose, also when another resource
  has the same name. You can choose up to five.
- Attach up to five files and ask about them together, such as a log and the metrics of the same hour.
- Add words while FDAI is still looking: with **Add to this look** selected, what you type goes into the next step of the
  same look. Under your words you see whether they were taken in. Words that come too late are asked after the answer.
- Choose **Automatic**, **Quick summary**, or **Deep analysis**. Automatic is right for most questions.

## Check the evidence

![An answer with its evidence](images/chat-answer.en.webp)

Before an important decision, check the evidence below the answer.

- **Answered from records**: the answer was made from real records.
- **Sources**: the records used for the answer. Open them for details.
- **Verified**: the answer passed the comparison with the records.
- **Chart**: measured values over time. Open **Show as a table** to read each value.

If the records do not contain something, the chat says that it does not know.

## Check a command before you copy it

When an answer holds Azure CLI commands, FDAI compares them with the list of real commands and with your resources. A
remark below the command says what is wrong or uncertain: a command or option that does not exist, a required option that
is missing, or a name that is not in the monitored scope. A command without a remark has a valid form. That does not mean
that it is safe to run, so read it first.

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
| Why messages pile up in Service Bus or Event Hubs | Why do messages pile up in sb-orders? |
| On which side an API Management call fails | Do the errors of apim-shop come from the gateway or from the backend? |
| Which function fails, since when and with what message | Which functions of func-batch fail? |
| How two slots of an App Service differ | How do the settings of the staging slot of web-shop differ? |
| Why Cosmos DB slows requests down | Why does cosmos-orders answer with 429? |
| Why a storage account or a key vault refuses access | Why does stshop answer with 403? |
| Which part of an application calls which, and where a disturbance begins | Which calls of web-shop fail, and where does it start? |
| Which queries slow a PostgreSQL or Azure SQL database down | Which queries make pg-orders slow? |
| What a Prometheus metric of an AKS cluster shows | Show the restarts for each pod of aks-prod from Prometheus. |
| Who still connects with an old TLS version, and where it can be raised | Which resources still allow TLS 1.0, and is anyone using it? |

The boot record needs boot diagnostics on the VM. An answer that puts a release next to the start of errors shows the
order of events, and that alone does not prove the cause. When you ask why something happened, a table below the
answer lists each possible cause as confirmed, ruled out, or not known, with the reason. A comparison of slots names the settings that differ and never
shows their values. For refused access, FDAI names the refused account and its address only when the resource sends its logs
to Log Analytics. Without them, it lists the reasons that the settings leave possible.

Five of these answers need something in Azure first. FDAI says so in the answer when it is missing:

- **Calls between services** come from Application Insights and are drawn as a map. Each call is compared with the same
  length of time before.
- **One request from start to end** also comes from Application Insights. Ask for the slowest or the newest failed request.
  The drawing shows every step on a time line, where the most time was lost, and where it failed first.
- **Slow queries** come from the query records that the database sends to Log Analytics. FDAI never signs in to the
  database, and it hides the values inside a query. Azure SQL gives no query text to a reader, so the answer has its hash.
- **Prometheus metrics** come from an Azure Monitor workspace. FDAI needs the **Monitoring Data Reader** role there, and a
  closed network must allow `*.prometheus.monitor.azure.com`.
- **Azure Data Explorer** needs the role **AllDatabasesViewer** on the cluster. The card below the answer has the command that
  gives it. FDAI lists databases and tables and runs read-only queries. A closed network must allow `*.kusto.windows.net`.

For a **Redis cache**, FDAI names what makes it slow: a busy processor, full memory, too many connections, or keys that
are thrown out. For a **VPN or ExpressRoute connection**, it says which tunnel or path is down, since when, and why, for
example because the shared key differs. The reason of a VPN failure is in the logs of the gateway, so its diagnostic setting
must send `TunnelDiagnosticLog` and `IKEDiagnosticLog` to Log Analytics. FDAI never reads the shared key.

## Calculate and get a file

Ask for a forecast, a conversion, a split of an address range, or a sorted or cleaned table, for example *Forecast next
month from the daily cost of the last 30 days and give me a CSV file*. FDAI writes a small program for the question and
runs it over everything it read. The program runs in a closed space without a network, and it cannot change anything.

The tables are below the answer. **Download CSV** saves one of them, and **Show the program** shows how the figures were
made. A table holds up to 2,000 rows, or fewer when they are long, and its heading says so when rows are missing. The
tables are saved with the chat and are also part of the Word, PowerPoint, and PDF files.

For a file that you attach, an administrator must first turn on **Send rows of an attached table to the AI model** in the
settings. E-mail and IP addresses in the result stay replaced by numbers. When the figures for a calculation are missing,
FDAI says so and does not estimate them.

## See what a change did

After a change that you asked for in the chat and that was approved and made, FDAI compares the minutes before and after
it by itself. About 13 minutes after the change, the same conversation gets a table of errors, response time and usage
with charts, and a line in the inbox behind the bell links to it. Fixed limits decide between better, worse and no clear
difference, and FDAI says so when no request came in after the change. The comparison shows what was measured and does
not prove that the change was the cause.

## Ask again and save

- **Edit and ask again**: changes your question and sends it again.
- **Copy and save**: copies the chat or saves it as a file.
- Search the chat list to find an earlier chat and continue it.
- **Leave while an answer is written**: FDAI writes it to the end. The chat list shows **Writing** and then
  **New answer**, and another screen tells you when it is ready. Select **Notify me when it is ready** to get
  a notification of the browser as well.

The chat is **Read-only**. It does not change a resource, even if you ask for it.

### Share an answer

Select **More** below an answer.

- **Download as Word** and **Download as PowerPoint** make a file with the tables and charts of the answer. Drawings that
  only work in the chat, such as a connection map, are named in the file but not drawn.
- **Send by mail or Teams** sends the question and the answer. Mail goes to the addresses you type, with a file if you
  choose one. Teams goes to the channel that gets your alerts. You need the right to handle operations, and the audit log
  records who sent it. An Owner first sets up mail or Teams under [Settings](settings.md).
- **Post to another service** puts the question and the answer into a form for a connected service, such as a GitHub issue
  or a Jira ticket. Check the text, remove names that must not leave your organization, and press the button. It is posted
  once, and the link to the entry appears. You can also write "create a GitHub issue from this". An Owner first picks a
  tool for writing under [Settings](settings.md#connect-outside-tools), or opens the repository under **Code repositories**
  and selects **Let people post issues**. For Azure DevOps this makes a work item. The saved token then needs the right
  to write issues or work items. What you posted is listed under **Posted entries**, above the list of conversations.
- **Azure support request** fills in a request to Microsoft. With **Attach the findings as a PDF**, the question, the
  answer, its tables and charts, and the sources go with it, and secret values are hidden. When Azure does not take the
  file, the request is still made, and you can add the PDF in the Azure portal yourself.
- **Save as report** keeps the answer under **Saved reports** in the chat list.

### See whether a posted entry was handled

Select **Posted entries** above the list of conversations. It shows the issues, tickets and work items that you posted from
an answer, with their state. FDAI asks the services again when you open the list, and **Check again now** asks for all of
them. You can also ask the chat "What is the status of the ticket I created last time?".

You see your own 50 newest entries. An entry leaves the list after 180 days. Nothing changes at the service.

When it says **Not known**, the reason stands below the entry. For entries posted with an outside tool, an Owner also picks
the tool for reading under [Settings](settings.md#connect-outside-tools): `getJiraIssue` for Jira and `issue_read` for
GitHub. Entries at a connected code repository need nothing more.

### Draft a guide from a repository

When an Owner has let the chat read the code of a repository, FDAI can read its files and draft a guide to the service.
Open the repository under **Code repositories** and select **Draft a guide**. You need at least the operator role.

The draft says what the service does, its parts, how to run and deploy it, the Azure resources it uses, the names of the
settings it needs, and its health addresses. It holds only what the files say, without an AI model, and never the value of
a setting. What the repository does not say is left as a list for you to fill in. Nothing is stored until you save it, and
then the chat reads the document.

### Keep a report up to date

Open **Saved reports** in the chat list. **Refresh** asks the same question again with the same lookups, and the answer of
before stays below the new one. A report can be downloaded as Word or PowerPoint, and deleted. Reports that were
saved without their question, such as text you edited by hand, can't be refreshed.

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

### Let another tool start a look

Set **How often** to **When another system calls** and save the check. FDAI shows an address and a signing key. Put both
into the webhook of GitHub or the alert contact point of Grafana. Another tool signs its message in the way that **How to
connect** shows.

Each call asks the question of the check, with the received message as an attachment. The caller only learns that the call
was accepted. The answer goes to the conversation of the check and to your inbox. A call without a correct signature is
refused, one check runs up to 24 times a day, and the other tool must be able to reach the address of your Console.

## Save a log query that worked

When an answer read logs, FDAI shows the query it used. Save a good one, and the chat takes it again for similar
questions instead of writing a new one.

1. Under the answer, open **Records read** and select the entry that read the logs.
2. Select **Save query**, give it a name, and describe what it answers.
3. Write a value that changes with each question in braces, such as `{app}`. The chat fills it in from the question.

**Saved queries**, above the list of conversations, shows them all. You can change one there, delete it, or select
**Run in the chat**. Everyone who uses this Console shares up to 30 queries. A saved query only reads, and every change
of it is recorded. FDAI refuses a query that leaves its resource or reads sign-in records of people.

## Write down how your team works

Under **Team procedures**, above the list of conversations, you write the order in which your team handles a problem. FDAI
then follows those steps when a question or an incident fits.

1. Choose a ready-made one, such as **Slow responses**, or **Write your own**.
2. Say when it applies: words in the question or incident, resource names, or both. `*` stands for any letters, so
   `web-*` fits every resource that begins with `web-`. To use a procedure at any time, name it in your question.
3. Write the steps, and select **Save the procedure**.

Select **FDAI looks first when a matching incident opens** to have a study of such incidents begin by itself, also for
medium and low ones. This needs the switch for automatic studies on the **Root Cause Analysis** screen.

**Check with the incidents of the last 30 days** shows which earlier incidents the procedure would have fitted. Select
**Make a test question** next to one to try the procedure before the next incident.

**Try it with a question and see the score** asks a question twice, without and with the procedure as it stands on the
screen, and compares both answers by up to 100 points. Your saved procedure stays as it is, and the answers are not kept
in your conversations. A trial uses the AI model about three times as much as a question, so only one runs at a time.

A procedure only says what to read and in which order. It gives no role, and a change still needs approval. Everyone
who uses this Console shares up to 30 procedures, and every change of one is recorded.

## Let the chat read documents from elsewhere

Your operating documents may already be in a wiki. Connect them, and the chat looks them up like a file that you added. An
Owner does this on **Governance > Knowledge** with **Connect documents**.

| Place | What is read | What it needs |
|-------|--------------|---------------|
| Web page | One page or PDF, and the pages below its address if you want | The page opens without a sign-in |
| Notion | The pages that you share with the integration, and the pages below them | A token that can only read content |
| Confluence | The pages of one space | The mail address and API token of an account that can read the space |
| SharePoint | The Word, PowerPoint, PDF, and Markdown files of one site, or of one folder | No password. FDAI uses its own Azure identity |

1. Choose the kind, and follow the steps that appear.
2. Select **Read and connect**. FDAI reads the documents first and connects the place only when that works.
3. Ask a question. An answer that uses such a document shows a link to the original and the day it was read.

For SharePoint, FDAI may read nothing at first. The same place then shows the commands that a Microsoft 365 administrator
runs once. They allow FDAI to read this one site and nothing else.

FDAI reads each place again every 6 hours. It never changes the originals. Passwords and keys in the text are hidden before
they are stored. One place brings up to 40 documents, and you can connect up to 12 places. When a place can't be read, the
documents from before stay in use, and the list says what to do. **Disconnect** removes its documents from the chat.

Everyone who uses this Console can see these documents, also when the original was open to a few people only. Connect only
what all of them may read. FDAI doesn't take a shared web link whose address holds a key after the question mark. When the
path of a link works as the key, don't connect it, because the address is shown.

Be careful with pages that strangers can edit. FDAI leaves out lines that give orders to the AI, but it can't find every
cleverly written text, and such a text can colour an answer. If you connect such pages, set your outside tools to **Ask
first** under **Settings > Integrations**. Then nothing is sent to them before you agree.

On a closed network, the firewall must allow `api.notion.com` for Notion, and the host name of the address for Confluence,
SharePoint, and web pages.

## Move checks, procedures and queries to another installation

Select **Move to another installation** at the top of **Regular checks**, **Team procedures**, or **Saved queries**.

1. Choose what to take along, and select **Export**. The file has no passwords, keys, people, or results. It does have your
   questions and resource names, so mind who gets it.
2. In the other installation, open the same place, select **Choose a file**, and look at the list. Something with a name
   that is already there stays unticked. For a query, write the resource that holds the logs there.
3. Select **Import**. Each entry says whether it was added, or why not.

Checks and procedures arrive switched off, so nothing runs before you have looked at it. A check that another tool starts
gets a new address and key.

## Keep what an answer learned

After a longer look, FDAI may offer a short note about a fact that helps the next time, such as where an application
writes its logs. Correct the text if needed and select **Save as a note**, or **Do not save**. FDAI keeps nothing without
your click. A saved note is read for 90 days when a question is about that resource, and is listed under
**Settings** with the other notes.

## Usage and scores

**Usage and scores**, above the list of conversations, lists your conversations of the last 30 days with their AI tokens,
estimated cost and a score from 1 to 5. Your own questions, regular checks and investigations in the background are
counted apart. The score follows from what was recorded, such as a vote, a missing answer or the same question asked
again, and each score names its reason. Select the low scores to find answers that need a second look. **Export** makes
a CSV file of the list. A model without a known price has an unknown cost, and FDAI does not show it as zero.

## Look inside a virtual machine, a pod or an app

Azure shows a virtual machine or a pod from the outside. When that isn't enough, FDAI offers to look inside. Ask for
example which program uses the CPU, why the memory grows, or whether one machine can reach another.

| Question | What FDAI looks at |
|----------|--------------------|
| Is it healthy? | Disks, memory, services and processes of a virtual machine |
| What uses the CPU? | The busiest programs and threads for one minute. For Java, also the methods that run most |
| What uses the memory? | The programs and threads. For Java, also the heap, the largest kinds of objects, the garbage collection and threads that wait for a lock |
| Can it reach that address? | Real connections to the address and port, and the packets that left and came back. The way that Azure's settings allow is drawn beside it |

The card shows the exact commands first. They only read, and they're always the same ones. A connection test opens the
connection and sends nothing over it. It also sees when other programs open a connection to the same address, but never
what they send. Select **Run once** and the commands run with your own rights. FDAI doesn't keep your
sign-in, asks again the next time, and records who ran them on which target.

For a pod you need the role **Azure Kubernetes Service Contributor Role** on the cluster. FDAI can't look into a pod of a
cluster that lets people in only with their Microsoft Entra ID account. For a web app on Windows, FDAI lists the processes
with their CPU and memory without a card, because the role Reader is enough. Azure doesn't list them for a web app on Linux.

## When a role is missing

When Azure refuses a read, a card below the answer names the account, the role and the place. Choose one:

- **Read once with my rights:** Sign in to Azure with the account that you use in the Console. FDAI reads what was
  refused once more for this question only, and does not store your sign-in. The next question asks again.
- **Give the role:** FDAI can read it from then on. You need the right to assign roles there, for example as Owner.
- **Ask an owner:** Shown when you cannot give the role yourself. Owners of the Console get your request in the inbox
  behind the bell, and you get the answer there. A request ends after 30 days.
- **Copy the command:** Send it to the person who may assign roles there.

The same card appears when you ask for a change and the account that carries out changes lacks a role. The role is
given for that one target, and the change still needs its approval.

The window for giving a role shows your own Azure role for each place. What you cannot give cannot be picked, and its
command is shown instead. If you can switch on a suitable role with Privileged Identity Management, the window links
to it.

A role does not have to stay. In the same window choose 8 hours, a day or a week instead of **Until taken back**. With Privileged
Identity Management, Azure takes the role back by itself. Without its license FDAI gives an ordinary role and reminds the
owners in the inbox when the time is over.

For a change, the window first offers **Until this change has ended**. Keep the window open, ask for the change again in
the chat, and approve it. When the change has ended, the window takes the role back and checks in Azure that it is gone.
**Take it back now** ends it earlier. If you close the window before that, FDAI reminds the owners after 4 hours.

An answer in Telegram or Slack names the missing role and links to it. When FDAI lacks a read permission in Microsoft
Entra ID, for example for the names of people, the card holds a command for a Global Administrator or Privileged Role
Administrator.

Some reads need a role that could also change things, so FDAI does not get it. You can only read them once with your own
rights:

- **Network Contributor:** the verdict of Azure Network Watcher on a connection, and why a server behind an
  Application Gateway is unhealthy.
- **Virtual Machine Contributor:** the boot record of a VM, and the commands that look inside it.
- **Website Contributor:** how the settings of two App Service slots differ.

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
