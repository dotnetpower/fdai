---
name: azure-test-resources
description: "Create Azure resources for a test and prove that they are gone afterwards. Use before any test installation, probe VM, or temporary cloud resource, and for cleaning up what a test left behind (Azure 시험 설치, 테스트 리소스 만들기, 시험 리소스 정리)."
argument-hint: "What to test on Azure"
---

# Azure test resources

A live Azure test needs the user's request. For the installation itself use `azure-deploy-runner`.

1. **Before you create.** Name the subscription, region, resource group, what it costs per day, and when it
   is deleted. A few small resources for a few hours need no further question. Ask first for anything that
   stays overnight or for GPU, AKS, a firewall, or several virtual machines.
2. **Names and tags.** Put everything in new resource groups named `rg-fdai-test-<topic>`, or
   `fdai-<topic>-rg-test` when the installer chooses the name. Tag each group
   `fdai:test=<topic>` and `fdai:delete-after=<YYYY-MM-DD>`. The topic names the feature, never a customer
   or a meeting, because names of test resources end up in evidence comments. Never put a test into an existing group.
3. **Keep a list** in the project memory from the first resource on, so that another session can clean up
   when this one ends. Include what lies outside the groups: Entra apps, role assignments, peerings on a hub
   network, DNS records.
4. **Clean up even when the test failed.** Save the logs, then delete. Delete only what is on your list.
   Never delete by a name pattern: groups that look like tests hold release and registry resources.
5. **Prove it.** Look up every item on the list and report what still exists. Deleting a group does not
   remove Entra apps, hub peerings, role assignments, or soft-deleted key vaults.

   ```bash
   az group list --tag "fdai:test=<topic>" -o table
   az ad app list --display-name "<name prefix>" --query "[].displayName" -o tsv
   ```

6. If a deletion is refused, say so with the name and the missing role. Do not work around it.
