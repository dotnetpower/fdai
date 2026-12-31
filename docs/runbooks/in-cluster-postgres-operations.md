---
title: In-cluster PostgreSQL Operations
---

# In-cluster PostgreSQL operations

Use this runbook when the FDAI database runs as the `fdai-postgres` StatefulSet inside your AKS cluster.
It shows how to back up and restore that database, and it states what FDAI does and doesn't do about
audit retention and password rotation.

> A managed PostgreSQL server is different. Azure keeps point-in-time backups of it, for 35 days with the
> production settings of the deployment script and for 7 days otherwise. See
> [Deep DB-DR restore drill](db-dr-drill.md). For a database in Azure Container Apps, see
> [Database backup and restore](../user-guide/lifecycle-hub-get-started.md#database-backup-and-restore).

## Present state

| Subject | What FDAI does | What the owner must do |
|---------|----------------|------------------------|
| Backup | Nothing on its own. The database has one pod and one disk | Run the backup on a schedule and store it outside the cluster |
| Audit retention | Never deletes a record of `audit_log`. The table grows without a limit | Decide the retention policy |
| Password rotation | Has no command for it | Don't change the password by hand. See [Password rotation](#password-rotation) |

## Owner and safeguards

- **Owner:** The operator of the cluster. A restore with `--replace` changes which data FDAI uses, so a
  second person who is responsible for FDAI approves it.
- **Scope:** One database in one namespace. The commands never delete a database or an audit record.
- **Stop when** the script reports an error, a damaged backup, a difference, or an open connection. In all
  of these cases the live database is unchanged.
- **Evidence:** Keep the script output and the `SHA256SUMS` file in your change record. FDAI doesn't write
  an audit record for a backup or a restore.

## Back up

### Prerequisites

- `kubectl` with access to the cluster, and permission to run commands in the `fdai-postgres-0` pod.
- A folder with enough space on your machine. The dump is compressed.

### Steps

```bash
scripts/deployment/azure/aks-postgres-backup.sh backup --dir ./fdai-backup-2026-12-26
```

FDAI keeps running. The new folder contains the dump, the database roles without passwords, and a
checksum of every table, all from the same moment.

**Move the folder to encrypted storage outside the cluster.** It contains all FDAI data, including audit
records. It doesn't contain the values in Key Vault. Some saved settings are encrypted with a key from
there, so protect Key Vault too.

## Restore

### Check a backup

This restores the backup into a new database on the same server and compares every table with the backup.
The live database stays as it is. The database disk needs space for a second copy.

```bash
scripts/deployment/azure/aks-postgres-backup.sh restore --dir ./fdai-backup-2026-12-26
```

A good backup ends with `VERIFIED`. The new database is named `fdai_restore_<time>`. The script doesn't
delete it, so remove it yourself when you no longer need it.

Record the copy and the restore under **Settings > System diagnostics > Backup and restore**. The Console
asks for a new copy when the last record is older than a month.

### Make a backup the live database

Everything that FDAI recorded after the backup isn't in the restored database. The previous database stays
on the server as `fdai_before_<time>`.

1. If the disk was lost, run your deployment command again, so that the empty database exists.
2. Save the size of each workload, then stop the workloads:

   ```bash
   kubectl -n fdai get deployments \
     -o jsonpath='{range .items[*]}{.metadata.name}{" "}{.spec.replicas}{"\n"}{end}' > fdai-replicas.txt
   kubectl -n fdai scale deployment --all --replicas=0
   ```

3. Restore and switch:

   ```bash
   scripts/deployment/azure/aks-postgres-backup.sh restore --dir ./fdai-backup-2026-12-26 --replace
   ```

   If you see that clients still use the live database, wait until their pods have stopped, then run the
   command again.
4. Start the workloads again:

   ```bash
   while read -r name replicas; do
     kubectl -n fdai scale deployment "$name" --replicas="$replicas" </dev/null
   done < fdai-replicas.txt
   ```

5. If the backup comes from an older FDAI version, run your deployment command with the installed version.
   It applies the missing database migrations.

To go back, stop the workloads and rename the two databases in the pod with `ALTER DATABASE ... RENAME TO`.

## Audit retention

FDAI never deletes audit records on its own, and no FDAI command does it. No retention period is
configured either. The [operating guide](../roadmap/operations/operating-and-verification.md) lists the
retention window as an open decision. Two facts matter for that decision:

- **Growth:** Each decision adds records, and the disk of the in-cluster database has a fixed size of
  32 GiB. A full disk stops the database. Watch the free space:

  ```bash
  kubectl -n fdai exec fdai-postgres-0 -c postgres -- df -h /var/lib/postgresql/data
  ```

- **Protection:** The database doesn't make `audit_log` read-only. FDAI services sign in as the database
  administrator, so nothing in the database prevents a change. A hash chain links the records, but the
  built-in check covers only the newest ones and compares the links, not the contents.

The owner of the installation must decide:

1. How long records must stay available, by law and by company policy.
2. Where older records go. Export and verify them before anyone removes a row.
3. Who may approve a removal, and how to record the last hash of the exported part. The chain of the
   remaining records starts after it.

Until then, keep every record and enlarge the disk when necessary.

## Password rotation

FDAI has no tested procedure to rotate the database password. The password is in three places that must
change together: the database role, the `pg-password` secret in Key Vault, and the connection string in the
`fdai-database-url` secret that the services read.

> **Don't change only the secret.** PostgreSQL reads the password from the secret only when it creates an
> empty database. After that, a new value in the secret doesn't change the password in the database, and
> clients that use the new value can't sign in.

If the password may be known to others, treat it as an incident and plan the change with the FDAI
maintainers. The network policy of the database accepts connections only from FDAI pods, which limits
the exposure until then.

## Validation limits

The backup and restore were tested with the full FDAI schema in a local Kubernetes cluster, including the
loss of the data volume, and in local containers
(`scripts/deployment/azure/tests/test-aks-postgres-backup.sh`). They weren't run on AKS or against a large
production database.

## Related docs

| To learn about | Read |
|----------------|------|
| Restore of a managed server | [Deep DB-DR restore drill](db-dr-drill.md) |
| Database storage growth in development | [Diagnose database storage growth](database-storage-efficiency.md) |
| Deployment options | [Deploy FDAI Console to Azure](../user-guide/azure-console-deployment.md) |
