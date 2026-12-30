# Copyright (c) 2026 FDAI contributors
# SPDX-License-Identifier: BUSL-1.1

module "document_ingestion_api" {
  source = "./modules/document-ingestion-api"

  name                 = var.name
  platform             = var.platform
  image                = var.image
  identity             = var.identity
  event_topics         = var.event_topics
  database             = var.database
  document_store       = var.document_store
  health               = var.health
  rollback             = var.rollback
  runtime_env          = var.runtime_env
  auth                 = var.auth
  rbac                 = var.rbac
  embedding            = var.embedding
  cors_allow_origins   = var.cors_allow_origins
  sharepoint_connector = var.sharepoint_connector
  stewardship_gitops   = var.stewardship_gitops
  channel_intake       = var.channel_intake
  scaling              = var.scaling
  tags                 = var.tags
}
