// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

// The function list of lite_features_browser.check.cjs for the screens the lite edition does not have.
// Their functions are in round_two_features.json.
//
// Run: node console_rs/tests/round_two_features_browser.check.cjs [the options of that check]
const path = require("node:path");
const { run } = require("./lite_features_browser.check.cjs");
const { SECOND_ROUND } = require("./lite_drawers_browser.check.cjs");

run(process.argv.slice(2), { ...SECOND_ROUND, file: path.join(__dirname, "round_two_features.json") }).then((code) => process.exit(code));
