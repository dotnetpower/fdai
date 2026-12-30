// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

import type { PanelProps } from "../panels";
import { currentRoute } from "../router";
import { DocumentIngestionRoute } from "./document-ingestion";
import { KnowledgeSourcesRoute } from "./knowledge-sources";

export default function KnowledgeDomainRoute(props: PanelProps) {
  return currentRoute().panelId === "documents"
    ? <DocumentIngestionRoute client={props.client} />
    : <KnowledgeSourcesRoute {...props} />;
}
