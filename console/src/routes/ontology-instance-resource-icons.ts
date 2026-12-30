// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

import { architectureNetworkIconUrlForResourceType } from "../components/architecture-network-icon-urls";

const appServicePlans = new URL(
  "../../../tools/architecture-diagrams/assets/azure/app-service-plans.svg",
  import.meta.url,
).href;
const apiManagementServices = new URL(
  "../../../tools/architecture-diagrams/assets/azure/api-management-services.svg",
  import.meta.url,
).href;
const alerts = new URL(
  "../../../tools/architecture-diagrams/assets/azure/alerts.svg",
  import.meta.url,
).href;
const azureOpenAi = new URL(
  "../../../tools/architecture-diagrams/assets/azure/azure-openai.svg",
  import.meta.url,
).href;
const cacheRedis = new URL(
  "../../../tools/architecture-diagrams/assets/azure/cache-redis.svg",
  import.meta.url,
).href;
const containerApps = new URL(
  "../../../tools/architecture-diagrams/assets/azure/container-apps.svg",
  import.meta.url,
).href;
const containerRegistry = new URL(
  "../../../tools/architecture-diagrams/assets/azure/container-registry.svg",
  import.meta.url,
).href;
const communicationServices = new URL(
  "../../../tools/architecture-diagrams/assets/azure/communication-services.svg",
  import.meta.url,
).href;
const cosmosDb = new URL(
  "../../../tools/architecture-diagrams/assets/azure/cosmos-db.svg",
  import.meta.url,
).href;
const dataCollectionRules = new URL(
  "../../../tools/architecture-diagrams/assets/azure/data-collection-rules.svg",
  import.meta.url,
).href;
const disks = new URL(
  "../../../tools/architecture-diagrams/assets/azure/disks.svg",
  import.meta.url,
).href;
const diskSnapshots = new URL(
  "../../../tools/architecture-diagrams/assets/azure/disk-snapshots.svg",
  import.meta.url,
).href;
const dnsPrivateResolver = new URL(
  "../../../tools/architecture-diagrams/assets/azure/dns-private-resolver.svg",
  import.meta.url,
).href;
const dnsZones = new URL(
  "../../../tools/architecture-diagrams/assets/azure/dns-zones.svg",
  import.meta.url,
).href;
const eventHubs = new URL(
  "../../../tools/architecture-diagrams/assets/azure/event-hubs.svg",
  import.meta.url,
).href;
const eventGridTopics = new URL(
  "../../../tools/architecture-diagrams/assets/azure/event-grid-topics.svg",
  import.meta.url,
).href;
const functionApps = new URL(
  "../../../tools/architecture-diagrams/assets/azure/function-apps.svg",
  import.meta.url,
).href;
const keyVault = new URL(
  "../../../tools/architecture-diagrams/assets/azure/key-vault.svg",
  import.meta.url,
).href;
const kubernetesServices = new URL(
  "../../../tools/architecture-diagrams/assets/azure/kubernetes-services.svg",
  import.meta.url,
).href;
const logicApps = new URL(
  "../../../tools/architecture-diagrams/assets/azure/logic-apps.svg",
  import.meta.url,
).href;
const managedIdentity = new URL(
  "../../../tools/architecture-diagrams/assets/azure/managed-identity.svg",
  import.meta.url,
).href;
const monitor = new URL(
  "../../../tools/architecture-diagrams/assets/azure/monitor.svg",
  import.meta.url,
).href;
const mysqlServer = new URL(
  "../../../tools/architecture-diagrams/assets/azure/mysql-server.svg",
  import.meta.url,
).href;
const nat = new URL(
  "../../../tools/architecture-diagrams/assets/azure/nat.svg",
  import.meta.url,
).href;
const postgresql = new URL(
  "../../../tools/architecture-diagrams/assets/azure/postgresql.svg",
  import.meta.url,
).href;
const privateEndpoint = new URL(
  "../../../tools/architecture-diagrams/assets/azure/private-endpoint.svg",
  import.meta.url,
).href;
const resourceGraph = new URL(
  "../../../tools/architecture-diagrams/assets/azure/resource-graph.svg",
  import.meta.url,
).href;
const resourceGroups = new URL(
  "../../../tools/architecture-diagrams/assets/azure/resource-groups.svg",
  import.meta.url,
).href;
const serviceBus = new URL(
  "../../../tools/architecture-diagrams/assets/azure/service-bus.svg",
  import.meta.url,
).href;
const sqlDatabase = new URL(
  "../../../tools/architecture-diagrams/assets/azure/sql-database.svg",
  import.meta.url,
).href;
const sqlServer = new URL(
  "../../../tools/architecture-diagrams/assets/azure/sql-server.svg",
  import.meta.url,
).href;
const staticWebApp = new URL(
  "../../../tools/architecture-diagrams/assets/azure/static-web-app.svg",
  import.meta.url,
).href;
const storageAccount = new URL(
  "../../../tools/architecture-diagrams/assets/azure/storage-account.svg",
  import.meta.url,
).href;
const subscriptions = new URL(
  "../../../tools/architecture-diagrams/assets/azure/subscriptions.svg",
  import.meta.url,
).href;
const virtualNetwork = new URL(
  "../../../tools/architecture-diagrams/assets/azure/virtual-network.svg",
  import.meta.url,
).href;
const vmScaleSets = new URL(
  "../../../tools/architecture-diagrams/assets/azure/vm-scale-sets.svg",
  import.meta.url,
).href;
const kubernetesCronJob = new URL(
  "../../../tools/architecture-diagrams/assets/kubernetes/cronjob.svg",
  import.meta.url,
).href;
const kubernetesDaemonSet = new URL(
  "../../../tools/architecture-diagrams/assets/kubernetes/ds.svg",
  import.meta.url,
).href;
const kubernetesDeployment = new URL(
  "../../../tools/architecture-diagrams/assets/kubernetes/deploy.svg",
  import.meta.url,
).href;
const kubernetesEndpoints = new URL(
  "../../../tools/architecture-diagrams/assets/kubernetes/ep.svg",
  import.meta.url,
).href;
const kubernetesIngress = new URL(
  "../../../tools/architecture-diagrams/assets/kubernetes/ing.svg",
  import.meta.url,
).href;
const kubernetesJob = new URL(
  "../../../tools/architecture-diagrams/assets/kubernetes/job.svg",
  import.meta.url,
).href;
const kubernetesNamespace = new URL(
  "../../../tools/architecture-diagrams/assets/kubernetes/ns.svg",
  import.meta.url,
).href;
const kubernetesNode = new URL(
  "../../../tools/architecture-diagrams/assets/kubernetes/node.svg",
  import.meta.url,
).href;
const kubernetesPod = new URL(
  "../../../tools/architecture-diagrams/assets/kubernetes/pod.svg",
  import.meta.url,
).href;
const kubernetesReplicaSet = new URL(
  "../../../tools/architecture-diagrams/assets/kubernetes/rs.svg",
  import.meta.url,
).href;
const kubernetesService = new URL(
  "../../../tools/architecture-diagrams/assets/kubernetes/svc.svg",
  import.meta.url,
).href;
const kubernetesStatefulSet = new URL(
  "../../../tools/architecture-diagrams/assets/kubernetes/sts.svg",
  import.meta.url,
).href;

const ICON_BY_RESOURCE_TYPE: Readonly<Record<string, string>> = Object.freeze({
  "compute.container-app": containerApps,
  "compute.container-app-environment": containerApps,
  "compute.container-app-job": containerApps,
  "compute.vm-scale-set": vmScaleSets,
  "compute.vm-shutdown-schedule":
    architectureNetworkIconUrlForResourceType("compute.vm") ?? resourceGraph,
  "action-group": monitor,
  "alert-rule": alerts,
  "application-insights": monitor,
  "api-gateway": apiManagementServices,
  "app-service-plan": appServicePlans,
  "communication-service": communicationServices,
  "compute.function": functionApps,
  "container-app": containerApps,
  "container-registry": containerRegistry,
  "data.object-storage": storageAccount,
  "data.postgresql": postgresql,
  "data-collection-rule": dataCollectionRules,
  "disk": disks,
  "disk-snapshot": diskSnapshots,
  "delivery.container-registry": containerRegistry,
  "email-domain": communicationServices,
  "email-service": communicationServices,
  "event-hub": eventHubs,
  "event-hubs": eventHubs,
  "event-grid-topic": eventGridTopics,
  "key-vault": keyVault,
  "log-workspace": monitor,
  "llm-endpoint": azureOpenAi,
  "managed-identity": managedIdentity,
  "metrics-workspace": monitor,
  "messaging.event-stream": eventHubs,
  "mysql-server": mysqlServer,
  "microsoft.app/containerapps": containerApps,
  "microsoft.app/managedenvironments": containerApps,
  "microsoft.containerregistry/registries": containerRegistry,
  "microsoft.dbforpostgresql/flexibleservers": postgresql,
  "microsoft.eventhub/namespaces": eventHubs,
  "microsoft.insights/components": monitor,
  "microsoft.keyvault/vaults": keyVault,
  "microsoft.operationalinsights/workspaces": monitor,
  "microsoft.storage/storageaccounts": storageAccount,
  "network.private-endpoint": privateEndpoint,
  "network.nat-gateway": nat,
  "network.dns-zone": dnsZones,
  "network.private-dns-zone": dnsZones,
  "network.private-dns-zone-group": dnsZones,
  "network.private-dns-zone-link": dnsZones,
  "network.dns-resolver": dnsPrivateResolver,
  "network.dns-resolver-inbound-endpoint": dnsPrivateResolver,
  "network.virtual-network": virtualNetwork,
  "object-storage": storageAccount,
  "nosql-database": cosmosDb,
  "observability.workspace": monitor,
  "postgresql": postgresql,
  "postgresql-server": postgresql,
  "private-endpoint": privateEndpoint,
  "resource-group": resourceGroups,
  "redis-enterprise": cacheRedis,
  "security.secret-store": keyVault,
  "secret-store": keyVault,
  "service-bus-namespace": serviceBus,
  "kubernetes-cluster": kubernetesServices,
  "kubernetes-node-pool": vmScaleSets,
  "kubernetes.cron-job": kubernetesCronJob,
  "kubernetes.daemon-set": kubernetesDaemonSet,
  "kubernetes.deployment": kubernetesDeployment,
  "kubernetes.endpoints": kubernetesEndpoints,
  // Upstream publishes no EndpointSlice or IngressClass glyph; see the catalog NOTICE.
  "kubernetes.endpoint-slice": kubernetesEndpoints,
  "kubernetes.ingress": kubernetesIngress,
  "kubernetes.ingress-class": kubernetesIngress,
  "kubernetes.job": kubernetesJob,
  "kubernetes.namespace": kubernetesNamespace,
  "kubernetes.node": kubernetesNode,
  "kubernetes.pod": kubernetesPod,
  "kubernetes.replica-set": kubernetesReplicaSet,
  "kubernetes.service": kubernetesService,
  "kubernetes.stateful-set": kubernetesStatefulSet,
  "storage-account": storageAccount,
  "static-web-app": staticWebApp,
  "sql-database": sqlDatabase,
  "sql-server": sqlServer,
  "subscription": subscriptions,
  "virtual-network": virtualNetwork,
  "workflow.logic-app": logicApps,
});

/** Returns a reviewed Azure icon for a Resource type, with a neutral Azure resource fallback. */
export function ontologyInstanceIconForResourceType(type: string): string {
  const normalized = type.trim().toLowerCase();
  return ICON_BY_RESOURCE_TYPE[normalized]
    ?? architectureNetworkIconUrlForResourceType(normalized)
    ?? resourceGraph;
}
