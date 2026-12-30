// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

import { getLocale } from "../../i18n";
import en from "./finding-notifications.en.json";
import ko from "./finding-notifications.ko.json";

export function findingNotificationText(key: keyof typeof en): string {
  return (getLocale() === "ko" ? ko[key] : en[key]) || en[key];
}
