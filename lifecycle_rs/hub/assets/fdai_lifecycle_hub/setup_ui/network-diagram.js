// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

"use strict";

// Draws the planned network as one SVG. Traffic runs from the operator on the left to the internet
// on the right. Every value comes from the network manifest of the server, so the picture shows the
// installation that the current choices create. The canvas stays light in the dark theme because
// the Azure icons are made for light backgrounds.
(() => {
  // The icons are unchanged copies from tools/architecture-diagrams/assets (see NOTICE.md there).
  // A unit test compares them with the originals.
  const ICONS = Object.freeze({
    "users": "<svg id=\"e24671f6-f501-4952-a2db-8b0b1d329c17\" xmlns=\"http://www.w3.org/2000/svg\" width=\"18\" height=\"18\" viewBox=\"0 0 18 18\"><defs><linearGradient id=\"be92901b-ec33-4c65-adf1-9b0eed06d677\" x1=\"9\" y1=\"6.88\" x2=\"9\" y2=\"20.45\" gradientUnits=\"userSpaceOnUse\"><stop offset=\"0.22\" stop-color=\"#32d4f5\" /><stop offset=\"1\" stop-color=\"#198ab3\" /></linearGradient><linearGradient id=\"b46fc246-25d8-4398-8779-1042e8cacae7\" x1=\"8.61\" y1=\"-0.4\" x2=\"9.6\" y2=\"11.92\" gradientUnits=\"userSpaceOnUse\"><stop offset=\"0.22\" stop-color=\"#32d4f5\" /><stop offset=\"1\" stop-color=\"#198ab3\" /></linearGradient></defs><title>Icon-identity-230</title><path d=\"M15.72,18a1.45,1.45,0,0,0,1.45-1.45.47.47,0,0,0,0-.17C16.59,11.81,14,8.09,9,8.09S1.34,11.24.83,16.39A1.46,1.46,0,0,0,2.14,18H15.72Z\" fill=\"url(#be92901b-ec33-4c65-adf1-9b0eed06d677)\" /><path d=\"M9,9.17a4.59,4.59,0,0,1-2.48-.73L9,14.86l2.44-6.38A4.53,4.53,0,0,1,9,9.17Z\" fill=\"#fff\" opacity=\"0.8\" /><circle cx=\"9.01\" cy=\"4.58\" r=\"4.58\" fill=\"url(#b46fc246-25d8-4398-8779-1042e8cacae7)\" /></svg>",
    "load-balancer": "<svg id=\"e1e71e29-065a-46f7-ad4b-52af36a0bfcb\" xmlns=\"http://www.w3.org/2000/svg\" width=\"18\" height=\"18\" viewBox=\"0 0 18 18\"><defs><linearGradient id=\"ef84663a-a7b6-46a7-a275-1e419f5eae62\" x1=\"9\" y1=\"19.85\" x2=\"9\" y2=\"-1.02\" gradientUnits=\"userSpaceOnUse\"><stop offset=\"0\" stop-color=\"#5e9624\" /><stop offset=\"0.02\" stop-color=\"#5f9724\" /><stop offset=\"1\" stop-color=\"#76bc2d\" /></linearGradient></defs><title>Icon-networking-62</title><path d=\"M.18,8.57,8.57.18a.6.6,0,0,1,.86,0l8.39,8.39a.6.6,0,0,1,0,.86l-8.4,8.4a.6.6,0,0,1-.84,0L.18,9.43A.6.6,0,0,1,.18,8.57Z\" fill=\"url(#ef84663a-a7b6-46a7-a275-1e419f5eae62)\" /><path d=\"M11.2,4,9.08,1.89a.12.12,0,0,0-.16,0L6.8,4a.1.1,0,0,0,.08.18H8.12a.11.11,0,0,1,.11.11v2a.11.11,0,0,0,.11.11H9.66a.11.11,0,0,0,.11-.11v-2a.11.11,0,0,1,.11-.11h1.24A.1.1,0,0,0,11.2,4Z\" fill=\"#b4ec36\" /><path d=\"M4,6.61,1.9,8.74a.11.11,0,0,0,0,.15L4,11a.11.11,0,0,0,.19-.08V9.69a.11.11,0,0,1,.11-.11h2a.1.1,0,0,0,.1-.11V8.15A.1.1,0,0,0,6.33,8h-2a.1.1,0,0,1-.11-.1V6.69A.11.11,0,0,0,4,6.61Z\" fill=\"#b4ec36\" /><path d=\"M14.08,11l2.13-2.12a.11.11,0,0,0,0-.15L14.08,6.61a.11.11,0,0,0-.18.08V7.94a.1.1,0,0,1-.11.1h-2a.1.1,0,0,0-.1.11V9.47a.1.1,0,0,0,.1.11h2a.11.11,0,0,1,.11.11v1.24A.11.11,0,0,0,14.08,11Z\" fill=\"#b4ec36\" /><path d=\"M11.79,9a2.79,2.79,0,1,0-3.54,2.67v.95a1.71,1.71,0,1,0,1.57,0v-1A2.77,2.77,0,0,0,11.79,9Z\" fill=\"#fff\" /><circle id=\"e99c3387-15c3-4f28-bd4b-cb209b430e06\" cx=\"9.01\" cy=\"8.99\" r=\"1.62\" fill=\"#5ea0ef\" /></svg>",
    "container-apps": "<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"18\" height=\"18\" viewBox=\"0 0 18 18\"><defs><linearGradient id=\"a3a44093-b157-426e-a8fe-cec9f9c23978\" x1=\"11.729\" y1=\"4.88\" x2=\"11.729\" y2=\"13.099\" gradientUnits=\"userSpaceOnUse\"><stop offset=\"0.001\" stop-color=\"#773adc\" /><stop offset=\"0.528\" stop-color=\"#6635bb\" /><stop offset=\"1\" stop-color=\"#552f99\" /></linearGradient><linearGradient id=\"ad838859-03f4-472f-81bc-ebc921d71335\" x1=\"6.35\" y1=\"13.914\" x2=\"6.35\" y2=\"4.198\" gradientUnits=\"userSpaceOnUse\"><stop offset=\"0.001\" stop-color=\"#773adc\" /><stop offset=\"0.307\" stop-color=\"#793ddd\" /><stop offset=\"0.532\" stop-color=\"#8046e1\" /><stop offset=\"0.731\" stop-color=\"#8c56e7\" /><stop offset=\"0.915\" stop-color=\"#9c6def\" /><stop offset=\"1\" stop-color=\"#a67af4\" /></linearGradient></defs><g id=\"ae82470d-7a6c-4dfe-8533-59d8ff948629\"><g><path d=\"M8.617,8.644H.639V1.784A1.16,1.16,0,0,1,1.788.624H8.617ZM1.63,7.653h6V1.594H1.788a.158.158,0,0,0-.158.158h0Z\" fill=\"#949494\" /><path d=\"M17.5,8.644H9.523V.624h6.828A1.16,1.16,0,0,1,17.5,1.784Zm-6.987-.991h6V1.784a.157.157,0,0,0-.123-.187.2.2,0,0,0-.035,0H10.513Z\" fill=\"#949494\" /><path d=\"M8.617,17.485H1.788A1.149,1.149,0,0,1,.639,16.347V9.476H8.617ZM1.63,10.467v5.88a.158.158,0,0,0,.158.158H7.626V10.467Z\" fill=\"#949494\" /><path d=\"M16.351,17.485H9.523V9.476H17.5v6.871A1.149,1.149,0,0,1,16.351,17.485Zm-5.838-.991h5.838a.157.157,0,0,0,.158-.158V10.467h-6Z\" fill=\"#949494\" /><path d=\"M14.6,6.294a.294.294,0,0,0-.2-.278L9.044,4.205A.128.128,0,0,0,9,4.2H9a.132.132,0,0,0-.133.133v9.445A.133.133,0,0,0,9,13.911H9a.138.138,0,0,0,.049-.01l5.365-2.145a.292.292,0,0,0,.184-.272Z\" fill=\"url(#a3a44093-b157-426e-a8fe-cec9f9c23978)\" /><path d=\"M8.966,4.2l-5.293.966a.161.161,0,0,0-.13.158V12.63a.16.16,0,0,0,.126.157L8.962,13.91a.161.161,0,0,0,.191-.121.22.22,0,0,0,0-.036V4.358A.16.16,0,0,0,9,4.2.163.163,0,0,0,8.966,4.2Z\" fill=\"url(#ad838859-03f4-472f-81bc-ebc921d71335)\" /><path d=\"M6.52,5.656v6.8l1.842.3V5.335Zm-2.262.367v5.955l1.6.326V5.754Z\" fill=\"#b796f9\" opacity=\"0.5\" /></g></g></svg>",
    "kubernetes-services": "<svg id=\"af6a2c42-bd48-4857-a479-aecf8b3de4f6\" xmlns=\"http://www.w3.org/2000/svg\" width=\"18\" height=\"18\" viewBox=\"0 0 18 18\"><defs><linearGradient id=\"b70c9cf1-bab8-47e0-bbdb-ce1cd664d268\" x1=\"2.94\" y1=\"3.74\" x2=\"8.67\" y2=\"3.74\" gradientUnits=\"userSpaceOnUse\"><stop offset=\"0\" stop-color=\"#b77af4\" /><stop offset=\"1\" stop-color=\"#773adc\" /></linearGradient><linearGradient id=\"beb69953-bd96-4515-8843-ac12546af936\" x1=\"9.13\" y1=\"3.79\" x2=\"14.85\" y2=\"3.79\" gradientUnits=\"userSpaceOnUse\"><stop offset=\"0\" stop-color=\"#b77af4\" /><stop offset=\"1\" stop-color=\"#773adc\" /></linearGradient><linearGradient id=\"a39c76e8-547e-4eb4-bc25-d81c0f8cda62\" x1=\"0.01\" y1=\"9.12\" x2=\"5.73\" y2=\"9.12\" gradientUnits=\"userSpaceOnUse\"><stop offset=\"0\" stop-color=\"#b77af4\" /><stop offset=\"1\" stop-color=\"#773adc\" /></linearGradient><linearGradient id=\"f0a2a491-17dc-4bb8-bbfc-ee58a5cf47da\" x1=\"6.18\" y1=\"9.08\" x2=\"11.9\" y2=\"9.08\" gradientUnits=\"userSpaceOnUse\"><stop offset=\"0\" stop-color=\"#b77af4\" /><stop offset=\"1\" stop-color=\"#773adc\" /></linearGradient><linearGradient id=\"efc6a56d-8585-417d-931a-1dac2114ccd0\" x1=\"12.35\" y1=\"9.13\" x2=\"18.08\" y2=\"9.13\" gradientUnits=\"userSpaceOnUse\"><stop offset=\"0\" stop-color=\"#b77af4\" /><stop offset=\"1\" stop-color=\"#773adc\" /></linearGradient><linearGradient id=\"e399aa93-341f-4df2-9c02-603b82b484c2\" x1=\"2.87\" y1=\"14.56\" x2=\"8.6\" y2=\"14.56\" gradientUnits=\"userSpaceOnUse\"><stop offset=\"0\" stop-color=\"#b77af4\" /><stop offset=\"1\" stop-color=\"#773adc\" /></linearGradient><linearGradient id=\"a152bba0-ba2b-483a-b8c1-0ae7de355990\" x1=\"9.05\" y1=\"14.6\" x2=\"14.78\" y2=\"14.6\" gradientUnits=\"userSpaceOnUse\"><stop offset=\"0\" stop-color=\"#b77af4\" /><stop offset=\"1\" stop-color=\"#773adc\" /></linearGradient></defs><title>Icon-compute-23</title><polygon points=\"5.8 1.22 2.94 1.75 2.94 5.65 5.8 6.26 8.67 5.11 8.67 2.2 5.8 1.22\" fill=\"url(#b70c9cf1-bab8-47e0-bbdb-ce1cd664d268)\" /><path d=\"M5.91,6.2,8.53,5.14A.2.2,0,0,0,8.65,5V2.36a.21.21,0,0,0-.13-.18l-2.65-.9H5.75l-2.6.48A.2.2,0,0,0,3,1.94V5.47a.19.19,0,0,0,.15.19l2.63.55A.32.32,0,0,0,5.91,6.2Z\" fill=\"none\" /><path d=\"M2.94,1.75v3.9l2.89.61v-5Zm1.22,3.6-.81-.16v-3l.81-.13Zm1.26.23-.93-.15V2l.93-.16Z\" fill=\"#341a6e\" /><polygon points=\"11.99 1.27 9.13 1.8 9.13 5.7 11.99 6.31 14.85 5.15 14.85 2.25 11.99 1.27\" fill=\"url(#beb69953-bd96-4515-8843-ac12546af936)\" /><path d=\"M9.13,1.8V5.7L12,6.31v-5Zm1.21,3.6-.81-.16v-3l.81-.13Zm1.26.23-.93-.15V2.05l.93-.17Z\" fill=\"#341a6e\" /><polygon points=\"2.87 6.6 0.01 7.13 0.01 11.03 2.87 11.64 5.74 10.49 5.74 7.58 2.87 6.6\" fill=\"url(#a39c76e8-547e-4eb4-bc25-d81c0f8cda62)\" /><path d=\"M0,7.13V11l2.89.61v-5Zm1.21,3.61-.81-.17v-3l.81-.14ZM2.48,11l-.93-.15V7.38l.93-.16Z\" fill=\"#341a6e\" /><polygon points=\"9.04 6.56 6.18 7.09 6.18 10.99 9.04 11.61 11.9 10.45 11.9 7.54 9.04 6.56\" fill=\"url(#f0a2a491-17dc-4bb8-bbfc-ee58a5cf47da)\" /><path d=\"M6.18,7.09V11l2.88.61v-5ZM7.39,10.7l-.81-.17v-3l.81-.14Zm1.26.22-.93-.15V7.34l.93-.16Z\" fill=\"#341a6e\" /><polygon points=\"15.21 6.61 12.35 7.14 12.35 11.04 15.21 11.65 18.08 10.5 18.08 7.59 15.21 6.61\" fill=\"url(#efc6a56d-8585-417d-931a-1dac2114ccd0)\" /><path d=\"M12.35,7.14V11l2.89.61v-5Zm1.22,3.61-.81-.17v-3l.81-.14Zm1.26.22-.93-.15V7.39l.93-.16Z\" fill=\"#341a6e\" /><polygon points=\"5.73 12.04 2.87 12.56 2.87 16.46 5.73 17.08 8.6 15.92 8.6 13.02 5.73 12.04\" fill=\"url(#e399aa93-341f-4df2-9c02-603b82b484c2)\" /><path d=\"M5.84,17,8.45,16a.18.18,0,0,0,.12-.18v-2.6A.2.2,0,0,0,8.44,13L5.8,12.1a.17.17,0,0,0-.12,0l-2.6.47a.19.19,0,0,0-.16.19v3.54a.19.19,0,0,0,.15.19L5.7,17A.23.23,0,0,0,5.84,17Z\" fill=\"none\" /><path d=\"M2.87,12.56v3.9l2.89.62V12Zm1.22,3.61L3.28,16V13l.81-.14Zm1.26.23-.93-.15V12.81l.93-.16Z\" fill=\"#341a6e\" /><polygon points=\"11.91 12.08 9.05 12.61 9.05 16.51 11.91 17.12 14.78 15.97 14.78 13.06 11.91 12.08\" fill=\"url(#a152bba0-ba2b-483a-b8c1-0ae7de355990)\" /><path d=\"M9.05,12.61v3.9l2.89.61v-5Zm1.22,3.61-.81-.17v-3l.81-.14Zm1.26.22-.93-.15V12.86l.93-.16Z\" fill=\"#341a6e\" /></svg>",
    "postgresql": "<svg id=\"fc890127-728b-4ac0-b5da-86cdfc191e86\" xmlns=\"http://www.w3.org/2000/svg\" width=\"18\" height=\"18\" viewBox=\"0 0 18 18\"><defs><linearGradient id=\"a28dee20-4c71-46b5-b957-804c67da725a\" x1=\"2.44\" y1=\"10.67\" x2=\"15.27\" y2=\"10.67\" gradientTransform=\"translate(0.14 -0.5) rotate(-0.01)\" gradientUnits=\"userSpaceOnUse\"><stop offset=\"0\" stop-color=\"#005ba1\" /><stop offset=\"0.07\" stop-color=\"#0060a9\" /><stop offset=\"0.36\" stop-color=\"#0071c8\" /><stop offset=\"0.52\" stop-color=\"#0078d4\" /><stop offset=\"0.64\" stop-color=\"#0074cd\" /><stop offset=\"0.82\" stop-color=\"#006abb\" /><stop offset=\"1\" stop-color=\"#005ba1\" /></linearGradient></defs><title>Icon-databases-131</title><path d=\"M9,5.14c-3.54,0-6.41-1-6.41-2.32V15.18c0,1.27,2.82,2.3,6.32,2.32H9c3.54,0,6.41-1,6.41-2.32V2.82C15.41,4.1,12.54,5.14,9,5.14Z\" fill=\"url(#a28dee20-4c71-46b5-b957-804c67da725a)\" /><path d=\"M15.41,2.82c0,1.28-2.87,2.32-6.41,2.32s-6.41-1-6.41-2.32S5.46.5,9,.5s6.41,1,6.41,2.32\" fill=\"#e8e8e8\" /><path d=\"M13.91,2.63c0,.82-2.2,1.48-4.91,1.48S4.08,3.45,4.08,2.64,6.28,1.16,9,1.16s4.91.66,4.91,1.47\" fill=\"#50e6ff\" /><path d=\"M9,3a11.65,11.65,0,0,0-3.9.57A11.53,11.53,0,0,0,9,4.11a11.47,11.47,0,0,0,3.89-.58A11.93,11.93,0,0,0,9,3Z\" fill=\"#198ab3\" /><path d=\"M12,9c0,.08,0,.24,0,.42a5.12,5.12,0,0,0-.08.63c0,.12,0,.3.05.46s0,.27,0,.36a1.68,1.68,0,0,1-.25.86.43.43,0,0,0,0,.07l.1.12a10.55,10.55,0,0,0,1.06-2.38h0c.28-.95.31-1.63.09-1.92a2.58,2.58,0,0,0-2.68-.86,3.29,3.29,0,0,1,.91.67A2.28,2.28,0,0,1,12,9Zm-.31.08a1.15,1.15,0,0,0-.79.09c-.29.18-.2.55,0,1a7.77,7.77,0,0,0,.35.85l.09.16h0c.05.08.08.15.11.2l.08.13a1.28,1.28,0,0,0,.18-.65,2.86,2.86,0,0,0,0-.33c0-.17,0-.36-.05-.49a6.1,6.1,0,0,1,.08-.69C11.71,9.24,11.72,9.13,11.73,9.05Zm-.3.41a.4.4,0,0,1-.18.1h0a.33.33,0,0,1-.14,0A.23.23,0,0,1,11,9.4h0c0-.07.11-.13.24-.15h.19s.09,0,.09.08A.2.2,0,0,1,11.43,9.46Zm-4.69.89c0-.07,0-.13,0-.17a1,1,0,0,0,0-.17,5.55,5.55,0,0,1,0-1A5.22,5.22,0,0,1,7,7.94,2.41,2.41,0,0,1,7.58,7,4.78,4.78,0,0,0,6.23,6.8a1.87,1.87,0,0,0-1.1.3A2,2,0,0,0,4.5,8.92,12.27,12.27,0,0,0,5,11.16c.34,1.14.73,1.84,1.07,1.95h0c.15.05.31,0,.47-.21.28-.34.54-.63.69-.8A1.88,1.88,0,0,1,6.74,10.35Zm.26.4a2.18,2.18,0,0,0,.06.56,1.5,1.5,0,0,0,.26.44,1.07,1.07,0,0,0,.35.25,1.09,1.09,0,0,0,.39.08c0-.17.14-.38.23-.6a4.35,4.35,0,0,0,.21-.59,6.61,6.61,0,0,0,0-1.11c0-.09,0-.19-.06-.3a.45.45,0,0,0-.12-.27l0,0A.66.66,0,0,0,8,9.08H7.8a1.56,1.56,0,0,0-.48.14A2,2,0,0,0,7,9.41v.11c0,.2,0,.41,0,.61v0a.86.86,0,0,1,0,.15l0,.39H7Zm.66-1.34,0,0a.46.46,0,0,1,.28,0,.6.6,0,0,1,.19.06c.09,0,.1.11.09.14h0a.37.37,0,0,1-.12.13A.3.3,0,0,1,8,9.73h0a.34.34,0,0,1-.28-.28Zm.74,3a.23.23,0,0,0-.13.06l-.14.17c-.17.21-.24.28-.73.38a.52.52,0,0,0-.26.1.58.58,0,0,0,.24.11,1.18,1.18,0,0,0,.72,0A1.7,1.7,0,0,0,8.45,13a.61.61,0,0,0,.2-.31.36.36,0,0,0-.1-.28A.15.15,0,0,0,8.4,12.39Zm4.61,0a1.63,1.63,0,0,1-1.13,0,.22.22,0,0,0-.14,0,.3.3,0,0,0-.17.14,1.09,1.09,0,0,0,0,.31,1.8,1.8,0,0,0,1.1-.1,1.36,1.36,0,0,0,.48-.34Zm-2.4-2.14c-.14-.41-.34-1,.18-1.36a1.35,1.35,0,0,1,.89-.15A3.18,3.18,0,0,0,11,7.64l-.1-.1-.06-.06h0a.34.34,0,0,0-.06-.06l0,0,0,0A2.34,2.34,0,0,0,10.11,7,2.63,2.63,0,0,0,9,6.78a1.52,1.52,0,0,0-.7.11A1.77,1.77,0,0,0,8,7a2.1,2.1,0,0,0-.74,1,5.84,5.84,0,0,0-.21,1,1.66,1.66,0,0,1,1-.23.84.84,0,0,1,.77.91,7.26,7.26,0,0,1,0,1.27,3.87,3.87,0,0,1-.23.63c-.06.17-.14.35-.18.49a.5.5,0,0,1,.38.14.66.66,0,0,1,.19.53H9c0,.08,0,.16,0,.24a6.55,6.55,0,0,0,.24,2.44.54.54,0,0,0,.24.21.6.6,0,0,0,.31.1,1.3,1.3,0,0,0,1-.34,1.05,1.05,0,0,0,.29-.66c.07-.45.22-1.7.24-2h0a.72.72,0,0,1,.09-.44.63.63,0,0,1,.27-.24A5.36,5.36,0,0,1,10.61,10.24Z\" fill=\"#f2f2f2\" /></svg>",
    "container-registry": "<svg id=\"e9f7ba73-56b8-4864-96ff-dce80bef729a\" xmlns=\"http://www.w3.org/2000/svg\" width=\"18\" height=\"18\" viewBox=\"0 0 18 18\"><defs><linearGradient id=\"bdf27dc6-025c-4805-8bfd-3a05defd3fbd\" x1=\"8.637\" y1=\"-1.991\" x2=\"8.637\" y2=\"16.739\" gradientUnits=\"userSpaceOnUse\"><stop offset=\"0\" stop-color=\"#5ea0ef\" /><stop offset=\"1\" stop-color=\"#0078d4\" /></linearGradient><linearGradient id=\"fcd6c6c7-e2eb-4a32-b914-3a8485585a1b\" x1=\"12.96\" y1=\"8.561\" x2=\"12.96\" y2=\"6.141\" gradientTransform=\"matrix(1, 0, 0, -1, 0, 20)\" gradientUnits=\"userSpaceOnUse\"><stop offset=\"0\" stop-color=\"#333132\" /><stop offset=\"1\" stop-color=\"#5b5a5c\" /></linearGradient></defs><path d=\"M7.43,8.178l2.589-1.573,7.255,2.731A3.664,3.664,0,0,0,16.23,7.49l-.01-.05A4.194,4.194,0,0,0,14,6.32a4.91,4.91,0,0,0-5.1-4.7A5.071,5.071,0,0,0,4.06,4.91,4.621,4.621,0,0,0,0,9.39a4.73,4.73,0,0,0,4.89,4.54H7.43Z\" fill=\"url(#bdf27dc6-025c-4805-8bfd-3a05defd3fbd)\" /><polygon points=\"10.07 7.159 10.08 11.439 17.99 13.119 17.99 10.139 10.07 7.159\" fill=\"#767676\" /><polyline points=\"10.07 7.159 7.93 8.459 7.93 12.439 10.08 11.439\" fill=\"#999\" /><polygon points=\"13.68 11.499 14.4 11.699 14.4 9.369 13.68 9.119 13.68 11.499\" fill=\"#a3a3a3\" /><polygon points=\"12.96 8.889 12.24 8.629 12.24 11.119 12.96 11.319 12.96 8.889\" fill=\"#a3a3a3\" /><polygon points=\"15.12 11.889 15.82 12.079 15.84 9.859 15.12 9.619 15.12 11.889\" fill=\"#a3a3a3\" /><polygon points=\"10.81 10.749 11.53 10.929 11.53 8.399 10.81 8.159 10.81 10.749\" fill=\"#a3a3a3\" /><polygon points=\"17.27 10.349 16.55 10.099 16.55 12.269 17.27 12.469 17.27 10.349\" fill=\"#a3a3a3\" /><path id=\"ef0d1b54-a1e7-4cb9-a4e5-8a8518e7c127\" d=\"M8.66,11.369l-.36.21V8.749l.36-.19Zm.71-3.22L9,8.389v2.75l.37-.2Z\" fill=\"#b3b3b3\" /><polygon points=\"17.99 13.119 15.83 13.859 7.93 12.439 10.08 11.439 17.99 13.119\" fill=\"url(#fcd6c6c7-e2eb-4a32-b914-3a8485585a1b)\" /><polygon points=\"17.99 16.169 10.04 17.679 10.08 12.089 17.99 13.559 17.99 16.169\" fill=\"#767676\" /><polygon points=\"10.81 16.759 10.81 13.209 11.53 13.299 11.53 16.639 10.81 16.759\" fill=\"#a3a3a3\" /><polygon points=\"12.96 16.399 12.24 16.529 12.24 13.389 12.96 13.499 12.96 16.399 12.96 16.399\" fill=\"#a3a3a3\" /><polygon points=\"13.68 16.289 13.68 13.569 14.4 13.659 14.4 16.159 13.68 16.289\" fill=\"#a3a3a3\" /><polygon points=\"15.83 15.909 15.12 16.039 15.12 13.749 15.83 13.859 15.83 15.909\" fill=\"#a3a3a3\" /><polygon points=\"17.29 15.679 16.55 15.809 16.55 13.929 17.24 14.019 17.29 15.679\" fill=\"#a3a3a3\" /><path id=\"b9f25eb4-4c88-45c2-bc4d-f992757d7e0e\" d=\"M7.93,16.4v-3.26l2.16-1v5.6Z\" fill=\"#999\" /><path id=\"eb9200a7-4693-4427-bdae-b33ce90ff7f2\" d=\"M8.61,16.389l-.32-.16v-2.76l.32-.15Zm.77-3.45-.38.19v3.48l.37.19v-3.86Z\" fill=\"#b3b3b3\" /></svg>",
    "storage-account": "<svg id=\"f2f04349-8aee-4413-84c9-a9053611b319\" xmlns=\"http://www.w3.org/2000/svg\" width=\"18\" height=\"18\" viewBox=\"0 0 18 18\"><defs><linearGradient id=\"ad4c4f96-09aa-4f91-ba10-5cb8ad530f74\" x1=\"9\" y1=\"15.83\" x2=\"9\" y2=\"5.79\" gradientUnits=\"userSpaceOnUse\"><stop offset=\"0\" stop-color=\"#b3b3b3\" /><stop offset=\"0.26\" stop-color=\"#c1c1c1\" /><stop offset=\"1\" stop-color=\"#e6e6e6\" /></linearGradient></defs><title>Icon-storage-86</title><path d=\"M.5,5.79h17a0,0,0,0,1,0,0v9.48a.57.57,0,0,1-.57.57H1.07a.57.57,0,0,1-.57-.57V5.79A0,0,0,0,1,.5,5.79Z\" fill=\"url(#ad4c4f96-09aa-4f91-ba10-5cb8ad530f74)\" /><path d=\"M1.07,2.17H16.93a.57.57,0,0,1,.57.57V5.79a0,0,0,0,1,0,0H.5a0,0,0,0,1,0,0V2.73A.57.57,0,0,1,1.07,2.17Z\" fill=\"#37c2b1\" /><path d=\"M2.81,6.89H15.18a.27.27,0,0,1,.26.27v1.4a.27.27,0,0,1-.26.27H2.81a.27.27,0,0,1-.26-.27V7.16A.27.27,0,0,1,2.81,6.89Z\" fill=\"#fff\" /><path d=\"M2.82,9.68H15.19a.27.27,0,0,1,.26.27v1.41a.27.27,0,0,1-.26.27H2.82a.27.27,0,0,1-.26-.27V10A.27.27,0,0,1,2.82,9.68Z\" fill=\"#37c2b1\" /><path d=\"M2.82,12.5H15.19a.27.27,0,0,1,.26.27v1.41a.27.27,0,0,1-.26.27H2.82a.27.27,0,0,1-.26-.27V12.77A.27.27,0,0,1,2.82,12.5Z\" fill=\"#258277\" /></svg>",
    "private-endpoint": "<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"18\" height=\"18\" viewBox=\"0 0 18 18\"><defs><linearGradient id=\"f386bb7a-bcb2-4b67-b5b2-06819618ff51\" x1=\"9.084\" y1=\"790.967\" x2=\"9.084\" y2=\"787.492\" gradientTransform=\"matrix(1, 0, 0, -1, 0, 791.516)\" gradientUnits=\"userSpaceOnUse\"><stop offset=\"0\" stop-color=\"#50e6ff\" /><stop offset=\"1\" stop-color=\"#32bedd\" /></linearGradient><linearGradient id=\"a62a9cad-b173-4785-ba81-8ee30d4dc6eb\" x1=\"9.065\" y1=\"13.843\" x2=\"9.065\" y2=\"10.368\" gradientUnits=\"userSpaceOnUse\"><stop offset=\"0\" stop-color=\"#5e9624\" /><stop offset=\"0.183\" stop-color=\"#629c25\" /><stop offset=\"0.435\" stop-color=\"#6dae2a\" /><stop offset=\"0.726\" stop-color=\"#7fcb30\" /><stop offset=\"0.822\" stop-color=\"#86d633\" /></linearGradient></defs><g id=\"bdcd7268-31fc-4163-9544-651d61f1498e\"><g><path d=\"M7.85,13.342a1.738,1.738,0,1,0,2.436-2.479,1.715,1.715,0,0,0-.626-.389V3.009H8.548v7.444a1.729,1.729,0,0,0-.7,2.891Z\" fill=\"#b3b3b3\" /><circle cx=\"9.084\" cy=\"2.209\" r=\"1.738\" fill=\"url(#f386bb7a-bcb2-4b67-b5b2-06819618ff51)\" /><g><path d=\"M2.632,10.449h.937a.3.3,0,0,1,.3.3v6.909a.6.6,0,0,1-.6.6H2.332a0,0,0,0,1,0,0V10.749A.3.3,0,0,1,2.632,10.449Z\" transform=\"translate(15.452 22.292) rotate(134.919)\" fill=\"#50e6ff\" /><path d=\"M2.581,6.093h.937a.3.3,0,0,1,.3.3v7.4a0,0,0,0,1,0,0H2.88a.6.6,0,0,1-.6-.6v-6.8A.3.3,0,0,1,2.581,6.093Z\" transform=\"translate(7.91 0.749) rotate(44.919)\" fill=\"#1490df\" /><path d=\"M14.132,10.449h.937a.6.6,0,0,1,.6.6v6.909a.3.3,0,0,1-.3.3h-.937a.3.3,0,0,1-.3-.3V10.449a0,0,0,0,1,0,0Z\" transform=\"translate(14.542 -6.333) rotate(45.081)\" fill=\"#50e6ff\" /><path d=\"M14.782,6.093h.937a0,0,0,0,1,0,0v7.4a.3.3,0,0,1-.3.3h-.937a.3.3,0,0,1-.3-.3v-6.8A.6.6,0,0,1,14.782,6.093Z\" transform=\"translate(32.558 6.424) rotate(135.081)\" fill=\"#1490df\" /></g><circle cx=\"9.065\" cy=\"12.106\" r=\"1.738\" fill=\"url(#a62a9cad-b173-4785-ba81-8ee30d4dc6eb)\" /></g></g></svg>",
    "dns-zones": "<svg id=\"a542cf39-2ba6-4206-8278-6a4f1c2452f5\" xmlns=\"http://www.w3.org/2000/svg\" width=\"18\" height=\"18\" viewBox=\"0 0 18 18\"><defs><radialGradient id=\"e7579f4d-36a3-4693-a726-7a6050ac5671\" cx=\"-6811.4\" cy=\"6729.69\" r=\"17\" gradientTransform=\"matrix(0.5, 0, 0, -0.5, 3414.91, 3374.05)\" gradientUnits=\"userSpaceOnUse\"><stop offset=\"0.18\" stop-color=\"#5ea0ef\" /><stop offset=\"1\" stop-color=\"#0078d4\" /></radialGradient></defs><title>Icon-networking-64</title><path id=\"f57e105d-6d2d-4ad7-b8c3-c10684c9f9b8\" d=\"M14.21,15.72A8.5,8.5,0,0,1,3.79,2.28l.09-.06a8.5,8.5,0,0,1,10.33,13.5\" fill=\"url(#e7579f4d-36a3-4693-a726-7a6050ac5671)\" /><path d=\"M9,1.31A7.69,7.69,0,1,0,16.69,9,7.7,7.7,0,0,0,9,1.31ZM14.15,3.9A7.37,7.37,0,0,1,12,4.7,8.83,8.83,0,0,0,10.75,2,7.2,7.2,0,0,1,14.15,3.9ZM9,1.74a6.59,6.59,0,0,1,1.09.09h0a7.48,7.48,0,0,1,1.53,3,15.12,15.12,0,0,1-5.45,0A7.38,7.38,0,0,1,7.68,1.89l0,0A7.34,7.34,0,0,1,9,1.74ZM7,2A8.72,8.72,0,0,0,5.73,4.68a5.58,5.58,0,0,1-1.9-.77A7.35,7.35,0,0,1,7,2ZM3.72,14a5.27,5.27,0,0,1,1.78-.76,7.08,7.08,0,0,0,1.35,2.72A7.25,7.25,0,0,1,3.72,14Zm6.41,2.2A7.08,7.08,0,0,1,9,16.26a6.83,6.83,0,0,1-1.44-.15l0,0a6,6,0,0,1-1.67-3,14.73,14.73,0,0,1,5.88,0,6,6,0,0,1-1.69,3Zm.73-.16a7.13,7.13,0,0,0,1.38-2.8,6.68,6.68,0,0,1,2,.83A7.13,7.13,0,0,1,10.86,16Zm1.48-3.22c.08-.36.15-.73.2-1.12l-.46.11c-.05.31-.1.62-.17.91a15.23,15.23,0,0,0-6.09,0c-.07-.27-.12-.56-.17-.86a.28.28,0,0,1,0-.09l-.46-.13a2.36,2.36,0,0,0,0,.28c0,.32.11.62.17.91a5.9,5.9,0,0,0-2,.85,7.24,7.24,0,0,1,.11-9.4,6.29,6.29,0,0,0,2.08.86c-.07.24-.13.5-.18.76s0,.25-.08.37l.47-.11,0-.17c.06-.26.12-.51.19-.75A14.89,14.89,0,0,0,9,5.48a15,15,0,0,0,2.78-.26c.07.27.14.56.2.85l.46.11q-.11-.54-.24-1a7.73,7.73,0,0,0,2.3-.91,7.22,7.22,0,0,1,.06,9.49A7.28,7.28,0,0,0,12.34,12.79Z\" fill=\"#5ea0ef\" /><path d=\"M3.69,7a7.92,7.92,0,0,1,1.16-.08,2.44,2.44,0,0,1,1.71.52A2,2,0,0,1,7.15,8.9a2.21,2.21,0,0,1-.61,1.64,2.6,2.6,0,0,1-1.86.61,9.17,9.17,0,0,1-1-.05Zm.55,3.73a4,4,0,0,0,.55,0A1.62,1.62,0,0,0,6.58,8.92,1.5,1.5,0,0,0,4.87,7.3a3.17,3.17,0,0,0-.63,0Z\" fill=\"#fff\" /><path d=\"M7.86,11.11V6.9h.59L9.8,9a12.18,12.18,0,0,1,.76,1.37h0c-.05-.56-.06-1.07-.06-1.73V6.9H11v4.21h-.55L9.13,9c-.29-.47-.57-1-.79-1.4h0c0,.53,0,1,0,1.74v1.8Z\" fill=\"#fff\" /><path d=\"M11.89,10.45a2,2,0,0,0,1,.27c.56,0,.88-.29.88-.72s-.22-.62-.79-.83-1.12-.6-1.12-1.2a1.22,1.22,0,0,1,1.37-1.14,2,2,0,0,1,.93.2L14,7.48a1.63,1.63,0,0,0-.8-.2c-.58,0-.8.34-.8.63s.26.59.84.81,1.08.62,1.08,1.24-.48,1.21-1.48,1.21a2.16,2.16,0,0,1-1.07-.27Z\" fill=\"#fff\" /></svg>",
    "route-table": "<svg id=\"ec71760d-ea07-41d5-9506-94a0f2677aa9\" xmlns=\"http://www.w3.org/2000/svg\" width=\"18\" height=\"18\" viewBox=\"0 0 18 18\"><defs><linearGradient id=\"ec6ad825-6008-44c0-8c46-d31711213827\" x1=\"10.56\" y1=\"7.77\" x2=\"10.56\" y2=\"19.24\" gradientUnits=\"userSpaceOnUse\"><stop offset=\"0.22\" stop-color=\"#32d4f5\" /><stop offset=\"1\" stop-color=\"#198ab3\" /></linearGradient><linearGradient id=\"b2c2be9e-0a70-4a83-ab8f-bf8022e67924\" x1=\"10.23\" y1=\"1.63\" x2=\"11.07\" y2=\"12.04\" gradientUnits=\"userSpaceOnUse\"><stop offset=\"0.22\" stop-color=\"#32d4f5\" /><stop offset=\"1\" stop-color=\"#198ab3\" /></linearGradient></defs><title>Icon-networking-82</title><path d=\"M16.23,17.17A1.21,1.21,0,0,0,17.46,16V15.8c-.49-3.86-2.69-7-6.89-7s-6.48,2.66-6.91,7a1.24,1.24,0,0,0,1.1,1.36H16.23Z\" fill=\"url(#ec6ad825-6008-44c0-8c46-d31711213827)\" /><path d=\"M10.57,9.71a3.86,3.86,0,0,1-2.1-.61l2.08,5.42,2.06-5.39A3.83,3.83,0,0,1,10.57,9.71Z\" fill=\"#fff\" opacity=\"0.8\" /><circle cx=\"10.57\" cy=\"5.84\" r=\"3.87\" fill=\"url(#b2c2be9e-0a70-4a83-ab8f-bf8022e67924)\" /><path d=\"M6,5.88V1A.16.16,0,0,0,5.84.83H4.57A.17.17,0,0,0,4.39,1V5.71a.18.18,0,0,1-.17.17H3.1A.12.12,0,0,1,3,5.76V4.45a.11.11,0,0,0-.19-.08L.59,6.57a.16.16,0,0,0,0,.24L2.79,9A.11.11,0,0,0,3,8.93V7.61A.11.11,0,0,1,3.1,7.5H5.84A.17.17,0,0,0,6,7.33V5.88Z\" fill=\"#0078d4\" /></svg>",
    "nat": "<svg id=\"b8a38613-92d9-40bd-9920-20dea78733ab\" xmlns=\"http://www.w3.org/2000/svg\" width=\"18\" height=\"18\" viewBox=\"0 0 18 18\"><defs><linearGradient id=\"bb278f11-acc5-4f81-a956-3c7e2103f9e0\" x1=\"9\" y1=\"18.17\" x2=\"9\" y2=\"1.506\" gradientTransform=\"translate(9 -3.728) rotate(45)\" gradientUnits=\"userSpaceOnUse\"><stop offset=\"0\" stop-color=\"#238ab0\" /><stop offset=\"0.109\" stop-color=\"#2da4c8\" /><stop offset=\"0.775\" stop-color=\"#3ed3f2\" /></linearGradient></defs><g><rect x=\"2.553\" y=\"2.553\" width=\"12.893\" height=\"12.893\" rx=\"0.591\" transform=\"translate(-3.728 9) rotate(-45)\" fill=\"url(#bb278f11-acc5-4f81-a956-3c7e2103f9e0)\" /><polygon points=\"14.092 10.067 13.734 9.709 13.734 8.33 10.877 8.33 10.877 9.85 12.158 9.85 8.94 13.069 5.721 9.85 7.023 9.85 7.023 8.33 3.885 8.33 3.885 9.85 4.004 9.85 3.788 10.067 8.286 14.565 8.94 13.912 9.593 14.565 14.092 10.067\" fill=\"#9cebff\" /><g><ellipse id=\"e7444779-97d4-41c0-b615-8f20dff7b430\" cx=\"3.977\" cy=\"9.09\" rx=\"1.577\" ry=\"1.585\" transform=\"translate(-5.271 5.494) rotate(-45.121)\" fill=\"#fff\" /><ellipse id=\"f49a3027-2a70-4956-8377-b9fde0692268\" cx=\"3.977\" cy=\"9.09\" rx=\"0.896\" ry=\"0.905\" transform=\"translate(-5.267 5.484) rotate(-45.061)\" fill=\"#86d633\" /><ellipse id=\"a1afee39-6bd9-4799-a876-a587d30d68e2\" cx=\"14.014\" cy=\"9.09\" rx=\"1.577\" ry=\"1.585\" transform=\"translate(-2.316 12.607) rotate(-45.121)\" fill=\"#fff\" /><ellipse id=\"e3be4992-7cb5-4729-a727-b6df3846a260\" cx=\"14.014\" cy=\"9.09\" rx=\"0.896\" ry=\"0.905\" transform=\"translate(-2.319 12.59) rotate(-45.061)\" fill=\"#86d633\" /></g><g><path d=\"M11.04,4.806l-2-2a.15.15,0,0,0-.213,0l-2,2a.15.15,0,0,0,.106.257H8.068a.107.107,0,0,1,.107.107V15.433H9.7V5.17A.107.107,0,0,1,9.8,5.063h1.131A.15.15,0,0,0,11.04,4.806Z\" fill=\"#fff\" /><ellipse id=\"b39a4da1-83b2-4022-9206-dc01785cf428\" cx=\"8.935\" cy=\"14.139\" rx=\"1.577\" ry=\"1.585\" transform=\"translate(-7.388 10.494) rotate(-45.121)\" fill=\"#fff\" /><ellipse id=\"fc8023b8-202d-4292-8ba0-f1db060a36ef\" cx=\"8.935\" cy=\"14.139\" rx=\"0.896\" ry=\"0.905\" transform=\"translate(-7.384 10.477) rotate(-45.061)\" fill=\"#86d633\" /></g></g></svg>",
    "public-ip": "<svg id=\"b90f7485-edb8-49cc-9118-bc054cf5c18e\" xmlns=\"http://www.w3.org/2000/svg\" width=\"18\" height=\"18\" viewBox=\"0 0 18 18\"><defs><linearGradient id=\"ad52e31e-75de-46af-9bdc-bea038ab4209\" x1=\"9\" y1=\"15.83\" x2=\"9\" y2=\"5.79\" gradientUnits=\"userSpaceOnUse\"><stop offset=\"0\" stop-color=\"#32bedd\" /><stop offset=\"0.18\" stop-color=\"#32caea\" /><stop offset=\"0.41\" stop-color=\"#32d2f2\" /><stop offset=\"0.78\" stop-color=\"#32d4f5\" /></linearGradient></defs><title>Icon-networking-69</title><path d=\"M.5,5.79h17a0,0,0,0,1,0,0v9.48a.57.57,0,0,1-.57.57H1.07a.57.57,0,0,1-.57-.57V5.79A0,0,0,0,1,.5,5.79Z\" fill=\"url(#ad52e31e-75de-46af-9bdc-bea038ab4209)\" /><path d=\"M1.07,2.17H16.93a.57.57,0,0,1,.57.57V5.79a0,0,0,0,1,0,0H.5a0,0,0,0,1,0,0V2.73A.57.57,0,0,1,1.07,2.17Z\" fill=\"#767676\" /><circle cx=\"12.82\" cy=\"10.19\" r=\"1.38\" fill=\"#f2f2f2\" /><circle cx=\"9.06\" cy=\"10.19\" r=\"1.38\" fill=\"#f2f2f2\" /><circle cx=\"5.18\" cy=\"10.19\" r=\"1.38\" fill=\"#f2f2f2\" /><rect x=\"2.79\" y=\"3.25\" width=\"12.43\" height=\"1.46\" rx=\"0.28\" fill=\"#f2f2f2\" /></svg>",
    "firewall": "<svg id=\"af463d32-ec10-44d9-a607-ebad6378a52b\" xmlns=\"http://www.w3.org/2000/svg\" width=\"18\" height=\"18\" viewBox=\"0 0 18 18\"><defs><linearGradient id=\"b012de7b-7a0e-4618-9fec-703622e3e8c3\" x1=\"9\" y1=\"14.14\" x2=\"9\" y2=\"1.38\" gradientUnits=\"userSpaceOnUse\"><stop offset=\"0\" stop-color=\"#0078d4\" /><stop offset=\"0.82\" stop-color=\"#5ea0ef\" /></linearGradient></defs><title>Icon-networking-84</title><path d=\"M18,10.14a4.06,4.06,0,0,0-3.51-3.89A5.1,5.1,0,0,0,9.24,1.38a5.23,5.23,0,0,0-5,3.41A4.82,4.82,0,0,0,0,9.43a4.9,4.9,0,0,0,5.07,4.71l.44,0h8.21a1.46,1.46,0,0,0,.22,0A4.1,4.1,0,0,0,18,10.14Z\" fill=\"url(#b012de7b-7a0e-4618-9fec-703622e3e8c3)\" /><path d=\"M14.29,11.19a.42.42,0,0,0-.42-.41H4.13a.42.42,0,0,0-.42.41v5a.42.42,0,0,0,.42.41h9.74a.42.42,0,0,0,.42-.41v-5Z\" fill=\"#821010\" /><rect x=\"4.3\" y=\"11.36\" width=\"2.87\" height=\"1.27\" fill=\"#e62323\" /><rect x=\"7.6\" y=\"11.36\" width=\"2.87\" height=\"1.27\" fill=\"#ff7381\" /><rect x=\"10.9\" y=\"11.36\" width=\"2.87\" height=\"1.27\" fill=\"#e62323\" /><rect x=\"4.3\" y=\"13.06\" width=\"1.19\" height=\"1.27\" fill=\"#e62323\" /><rect x=\"12.58\" y=\"13.06\" width=\"1.19\" height=\"1.27\" fill=\"#ff7381\" /><rect x=\"5.92\" y=\"13.06\" width=\"2.87\" height=\"1.27\" fill=\"#ff7381\" /><rect x=\"9.23\" y=\"13.06\" width=\"2.87\" height=\"1.27\" fill=\"#e62323\" /><rect x=\"4.3\" y=\"14.76\" width=\"2.87\" height=\"1.27\" fill=\"#e62323\" /><rect x=\"7.6\" y=\"14.76\" width=\"2.87\" height=\"1.27\" fill=\"#ff7381\" /><rect x=\"10.9\" y=\"14.76\" width=\"2.87\" height=\"1.27\" fill=\"#e62323\" /></svg>",
    "monitor": "<svg id=\"e4e764cd-2e73-472f-b88a-bf8bfc2c2994\" xmlns=\"http://www.w3.org/2000/svg\" width=\"18\" height=\"18\" viewBox=\"0 0 18 18\"><defs><radialGradient id=\"ac8b32da-30ca-4b92-8d0f-8d2d5ef278a0\" cx=\"5.72\" cy=\"7.45\" r=\"8.42\" gradientTransform=\"translate(3.23 1.51) scale(1.01 1.01)\" gradientUnits=\"userSpaceOnUse\"><stop offset=\"0.18\" stop-color=\"#5ea0ef\" /><stop offset=\"0.56\" stop-color=\"#5c9fee\" /><stop offset=\"0.69\" stop-color=\"#559ced\" /><stop offset=\"0.78\" stop-color=\"#4a97e9\" /><stop offset=\"0.86\" stop-color=\"#3990e4\" /><stop offset=\"0.93\" stop-color=\"#2387de\" /><stop offset=\"0.99\" stop-color=\"#087bd6\" /><stop offset=\"1\" stop-color=\"#0078d4\" /></radialGradient><radialGradient id=\"a9954820-cb38-4943-9842-f0a568d2b015\" cx=\"28.18\" cy=\"202.29\" r=\"2.7\" gradientTransform=\"translate(-17.77 -185.01) scale(0.95)\" gradientUnits=\"userSpaceOnUse\"><stop offset=\"0.19\" stop-color=\"#8c8e90\" /><stop offset=\"0.35\" stop-color=\"#848688\" /><stop offset=\"0.6\" stop-color=\"#6e7071\" /><stop offset=\"0.91\" stop-color=\"#4a4b4c\" /><stop offset=\"1\" stop-color=\"#3e3f3f\" /></radialGradient></defs><title>Icon-manage-317</title><ellipse cx=\"9\" cy=\"9\" rx=\"8.5\" ry=\"8.47\" fill=\"url(#ac8b32da-30ca-4b92-8d0f-8d2d5ef278a0)\" /><ellipse cx=\"9\" cy=\"9\" rx=\"7.4\" ry=\"7.37\" fill=\"#fff\" /><path d=\"M2.72,9.44a6.24,6.24,0,0,0,1.82,4l2-2a3.53,3.53,0,0,1-1-2Z\" fill=\"#9cebff\" /><path d=\"M13.13,4.27A6.25,6.25,0,0,0,9.44,2.74V5.53a3.41,3.41,0,0,1,1.71.7Z\" fill=\"#32bedd\" /><path d=\"M4.87,4.27l2,2a3.41,3.41,0,0,1,1.71-.7V2.74A6.25,6.25,0,0,0,4.87,4.27Z\" fill=\"#32bedd\" /><path d=\"M11.78,6.85a3.6,3.6,0,0,1,.71,1.71h2.79a6.16,6.16,0,0,0-1.53-3.67Z\" fill=\"#32bedd\" /><path d=\"M6.22,6.85l-2-2A6.16,6.16,0,0,0,2.72,8.56H5.51A3.6,3.6,0,0,1,6.22,6.85Z\" fill=\"#50e6ff\" /><path d=\"M14.14,7a.45.45,0,0,0-.57-.25L9.45,8.41l.32.81,4.12-1.63A.44.44,0,0,0,14.14,7Z\" fill=\"#f04049\" /><ellipse cx=\"9\" cy=\"9\" rx=\"1.2\" ry=\"1.2\" fill=\"url(#a9954820-cb38-4943-9842-f0a568d2b015)\" /></svg>",
    "azure-openai": "<svg id=\"uuid-adbdae8e-5a41-46d1-8c18-aa73cdbfee32\" xmlns=\"http://www.w3.org/2000/svg\" width=\"18\" height=\"18\" viewBox=\"0 0 18 18\"><defs><radialGradient id=\"uuid-2a7407aa-b787-48dd-a96a-0d81ab6e93bb\" cx=\"-67.981\" cy=\"793.199\" r=\".45\" gradientTransform=\"translate(-17939.03 20368.029) rotate(45) scale(25.091 -34.149)\" gradientUnits=\"userSpaceOnUse\"><stop offset=\"0\" stop-color=\"#83b9f9\" /><stop offset=\"1\" stop-color=\"#0078d4\" /></radialGradient></defs><path d=\"m0,2.7v12.6c0,1.491,1.209,2.7,2.7,2.7h12.6c1.491,0,2.7-1.209,2.7-2.7V2.7c0-1.491-1.209-2.7-2.7-2.7H2.7C1.209,0,0,1.209,0,2.7ZM10.8,0v3.6c0,3.976,3.224,7.2,7.2,7.2h-3.6c-3.976,0-7.199,3.222-7.2,7.198v-3.598c0-3.976-3.224-7.2-7.2-7.2h3.6c3.976,0,7.2-3.224,7.2-7.2Z\" fill=\"url(#uuid-2a7407aa-b787-48dd-a96a-0d81ab6e93bb)\" stroke-width=\"0\" /></svg>",
    "virtual-network": "<svg id=\"a1606a52-fb14-4637-87de-4d524bba1829\" xmlns=\"http://www.w3.org/2000/svg\" width=\"18\" height=\"18\" viewBox=\"0 0 18 18\"><defs><linearGradient id=\"f020fb7e-2243-4501-8153-5d69bd3c34f7\" x1=\"9.88\" y1=\"8.59\" x2=\"11.52\" y2=\"10.23\" gradientTransform=\"translate(2.03 -0.4) rotate(-0.08)\" gradientUnits=\"userSpaceOnUse\"><stop offset=\"0\" stop-color=\"#86d633\" /><stop offset=\"1\" stop-color=\"#5e9624\" /></linearGradient><linearGradient id=\"b3c2bc94-8c7c-48a2-9719-6ee899a43a97\" x1=\"6.18\" y1=\"8.59\" x2=\"7.81\" y2=\"10.23\" gradientUnits=\"userSpaceOnUse\"><stop offset=\"0\" stop-color=\"#86d633\" /><stop offset=\"1\" stop-color=\"#5e9624\" /></linearGradient><linearGradient id=\"e900c35d-0958-4d4f-b28f-302eeaaf52f5\" x1=\"2.48\" y1=\"8.59\" x2=\"4.11\" y2=\"10.23\" gradientUnits=\"userSpaceOnUse\"><stop offset=\"0\" stop-color=\"#86d633\" /><stop offset=\"1\" stop-color=\"#5e9624\" /></linearGradient></defs><title>Icon-networking-61</title><circle cx=\"12.74\" cy=\"8.99\" r=\"1.16\" fill=\"url(#f020fb7e-2243-4501-8153-5d69bd3c34f7)\" /><circle cx=\"9.04\" cy=\"9\" r=\"1.16\" fill=\"url(#b3c2bc94-8c7c-48a2-9719-6ee899a43a97)\" /><circle cx=\"5.34\" cy=\"9\" r=\"1.16\" fill=\"url(#e900c35d-0958-4d4f-b28f-302eeaaf52f5)\" /><path d=\"M2.61,7.28h.94a.3.3,0,0,1,.3.3v6.94a.6.6,0,0,1-.6.6H2.31a0,0,0,0,1,0,0V7.58a.3.3,0,0,1,.3-.3Z\" transform=\"translate(13.18 16.93) rotate(134.92)\" fill=\"#50e6ff\" /><path d=\"M2.56,2.91H3.5a.3.3,0,0,1,.3.3v7.43a0,0,0,0,1,0,0H2.86a.6.6,0,0,1-.6-.6V3.21a.3.3,0,0,1,.3-.3Z\" transform=\"translate(5.66 -0.16) rotate(44.92)\" fill=\"#1490df\" /><path d=\"M14.15,7.28h.94a.6.6,0,0,1,.6.6v6.94a.3.3,0,0,1-.3.3h-.94a.3.3,0,0,1-.3-.3V7.28a0,0,0,0,1,0,0Z\" transform=\"translate(12.32 -7.28) rotate(45.08)\" fill=\"#50e6ff\" /><path d=\"M14.81,2.91h.94a0,0,0,0,1,0,0v7.43a.3.3,0,0,1-.3.3H14.5a.3.3,0,0,1-.3-.3V3.51a.6.6,0,0,1,.6-.6Z\" transform=\"translate(30.36 0.99) rotate(135.08)\" fill=\"#1490df\" /></svg>",
    "subnet": "<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"18\" height=\"18\" viewBox=\"0 0 18 18\"><defs><linearGradient id=\"bceb60dd-8b8c-4098-94f8-aeb4db2edaef\" x1=\"9.033\" y1=\"10.305\" x2=\"9.033\" y2=\"7.695\" gradientUnits=\"userSpaceOnUse\"><stop offset=\"0\" stop-color=\"#5e9624\" /><stop offset=\"0.241\" stop-color=\"#6fb02a\" /><stop offset=\"0.501\" stop-color=\"#7cc52f\" /><stop offset=\"0.756\" stop-color=\"#83d232\" /><stop offset=\"1\" stop-color=\"#86d633\" /></linearGradient></defs><g id=\"ac75c21e-2a93-464f-8048-f1518dab8b75\"><g><path d=\"M9.031,7.7A1.305,1.305,0,1,0,10.338,9,1.305,1.305,0,0,0,9.031,7.7Z\" fill=\"url(#bceb60dd-8b8c-4098-94f8-aeb4db2edaef)\" /><g><path d=\"M2.961,7.374h.888a.284.284,0,0,1,.284.284v6.551a.568.568,0,0,1-.568.568H2.677a0,0,0,0,1,0,0V7.659A.284.284,0,0,1,2.961,7.374Z\" transform=\"translate(13.653 16.485) rotate(134.919)\" fill=\"#50e6ff\" /><path d=\"M2.913,3.244H3.8a.284.284,0,0,1,.284.284v7.015a0,0,0,0,1,0,0H3.2a.568.568,0,0,1-.568-.568V3.528a.284.284,0,0,1,.284-.284Z\" transform=\"translate(5.847 -0.358) rotate(44.919)\" fill=\"#1490df\" /><path d=\"M13.867,7.374h.888a.568.568,0,0,1,.568.568v6.551a.284.284,0,0,1-.284.284h-.888a.284.284,0,0,1-.284-.284V7.374a0,0,0,0,1,0,0Z\" transform=\"translate(12.132 -7.079) rotate(45.081)\" fill=\"#50e6ff\" /><path d=\"M14.483,3.244h.888a0,0,0,0,1,0,0v7.015a.284.284,0,0,1-.284.284H14.2a.284.284,0,0,1-.284-.284V3.812a.568.568,0,0,1,.568-.568Z\" transform=\"translate(29.879 1.435) rotate(135.081)\" fill=\"#1490df\" /></g></g></g></svg>",
    "resource-groups": "<svg id=\"a685cc8c-32ba-4d54-91da-3a125cb58ded\" xmlns=\"http://www.w3.org/2000/svg\" width=\"18\" height=\"18\" viewBox=\"0 0 18 18\"><title>Icon-general-7</title><g><g><path d=\"M.5,15.08a.16.16,0,0,0,.08.14l1.16.65L3.7,17a.17.17,0,0,0,.23-.06l.66-1.12a.16.16,0,0,0-.06-.21l-2.3-1.3a.17.17,0,0,1-.08-.14V3.85a.16.16,0,0,1,.08-.14l2.3-1.3a.16.16,0,0,0,.06-.21L3.93,1.08A.17.17,0,0,0,3.7,1L1.78,2.11l-1.2.67a.16.16,0,0,0-.08.14V15.08Z\" fill=\"#949494\" /><path d=\"M2.14,3.77l.06-.06,2.3-1.3a.14.14,0,0,0,.06-.21L3.9,1.08A.15.15,0,0,0,3.68,1L1.75,2.11.56,2.78s-.05,0-.06.06l.9.51Z\" fill=\"#a3a3a3\" /><path d=\"M4.5,15.59l-2.3-1.3a.22.22,0,0,1-.07-.09l-1.62,1,.05,0,1.15.65,2,1.11a.15.15,0,0,0,.22-.06l.66-1.12A.14.14,0,0,0,4.5,15.59Z\" fill=\"#a3a3a3\" /></g><path d=\"M17.5,15.08a.16.16,0,0,1-.08.14l-1.16.65L14.3,17a.17.17,0,0,1-.23-.06l-.66-1.12a.16.16,0,0,1,.06-.21l2.3-1.3a.17.17,0,0,0,.08-.14V3.85a.16.16,0,0,0-.08-.14l-2.3-1.3a.16.16,0,0,1-.06-.21l.66-1.12A.17.17,0,0,1,14.3,1l1.92,1.09,1.2.67a.16.16,0,0,1,.08.14V15.08Z\" fill=\"#949494\" /><path d=\"M15.86,3.77l-.06-.06-2.3-1.3a.14.14,0,0,1-.06-.21l.66-1.12A.15.15,0,0,1,14.32,1l1.93,1.09,1.19.67s0,0,.06.06l-.9.51Z\" fill=\"#a3a3a3\" /><path d=\"M13.5,15.59l2.3-1.3a.22.22,0,0,0,.07-.09l1.62,1,0,0-1.15.65-2,1.11a.15.15,0,0,1-.22-.06l-.66-1.12A.14.14,0,0,1,13.5,15.59Z\" fill=\"#a3a3a3\" /><polygon points=\"14.31 5.93 14.31 12.07 8.99 15.16 8.99 9.01 14.31 5.93\" fill=\"#32bedd\" /><polygon points=\"14.31 5.93 9 9.02 3.68 5.93 9 2.84 14.31 5.93\" fill=\"#9cebff\" /><polygon points=\"8.99 9.02 8.99 15.16 3.68 12.07 3.68 5.93 8.99 9.02\" fill=\"#50e6ff\" /><polygon points=\"3.68 12.07 8.99 9.01 8.99 15.16 3.68 12.07\" fill=\"#9cebff\" /><polygon points=\"14.31 12.07 8.99 9.01 8.99 15.16 14.31 12.07\" fill=\"#50e6ff\" /></g></svg>",
    "deploy": "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"no\"?>\n<!-- Created with Inkscape (http://www.inkscape.org/) -->\n\n<svg\n   xmlns:dc=\"http://purl.org/dc/elements/1.1/\"\n   xmlns:cc=\"http://creativecommons.org/ns#\"\n   xmlns:rdf=\"http://www.w3.org/1999/02/22-rdf-syntax-ns#\"\n   xmlns:svg=\"http://www.w3.org/2000/svg\"\n   xmlns=\"http://www.w3.org/2000/svg\"\n   xmlns:sodipodi=\"http://sodipodi.sourceforge.net/DTD/sodipodi-0.dtd\"\n   xmlns:inkscape=\"http://www.inkscape.org/namespaces/inkscape\"\n   width=\"18.035334mm\"\n   height=\"17.500378mm\"\n   viewBox=\"0 0 18.035334 17.500378\"\n   version=\"1.1\"\n   id=\"svg13826\"\n   inkscape:version=\"0.91 r13725\"\n   sodipodi:docname=\"deploy.svg\">\n  <defs\n     id=\"defs13820\" />\n  <sodipodi:namedview\n     id=\"base\"\n     pagecolor=\"#ffffff\"\n     bordercolor=\"#666666\"\n     borderopacity=\"1.0\"\n     inkscape:pageopacity=\"0.0\"\n     inkscape:pageshadow=\"2\"\n     inkscape:zoom=\"8\"\n     inkscape:cx=\"-12.090004\"\n     inkscape:cy=\"33.752239\"\n     inkscape:document-units=\"mm\"\n     inkscape:current-layer=\"layer1\"\n     showgrid=\"false\"\n     inkscape:window-width=\"1440\"\n     inkscape:window-height=\"775\"\n     inkscape:window-x=\"0\"\n     inkscape:window-y=\"1\"\n     inkscape:window-maximized=\"1\"\n     fit-margin-top=\"0\"\n     fit-margin-left=\"0\"\n     fit-margin-right=\"0\"\n     fit-margin-bottom=\"0\" />\n  <metadata\n     id=\"metadata13823\">\n    <rdf:RDF>\n      <cc:Work\n         rdf:about=\"\">\n        <dc:format>image/svg+xml</dc:format>\n        <dc:type\n           rdf:resource=\"http://purl.org/dc/dcmitype/StillImage\" />\n        <dc:title />\n      </cc:Work>\n    </rdf:RDF>\n  </metadata>\n  <g\n     inkscape:label=\"Calque 1\"\n     inkscape:groupmode=\"layer\"\n     id=\"layer1\"\n     transform=\"translate(-0.99262638,-1.174181)\">\n    <g\n       id=\"g70\"\n       transform=\"matrix(1.0148887,0,0,1.0148887,16.902146,-2.698726)\">\n      <path\n         inkscape:export-ydpi=\"250.55\"\n         inkscape:export-xdpi=\"250.55\"\n         inkscape:export-filename=\"new.png\"\n         inkscape:connector-curvature=\"0\"\n         id=\"path3055\"\n         d=\"m -6.8492015,4.2724668 a 1.1191255,1.1099671 0 0 0 -0.4288818,0.1085303 l -5.8524037,2.7963394 a 1.1191255,1.1099671 0 0 0 -0.605524,0.7529759 l -1.443828,6.2812846 a 1.1191255,1.1099671 0 0 0 0.151943,0.851028 1.1191255,1.1099671 0 0 0 0.06362,0.08832 l 4.0508,5.036555 a 1.1191255,1.1099671 0 0 0 0.874979,0.417654 l 6.4961011,-0.0015 a 1.1191255,1.1099671 0 0 0 0.8749788,-0.416906 L 1.3818872,15.149453 A 1.1191255,1.1099671 0 0 0 1.5981986,14.210104 L 0.15212657,7.9288154 A 1.1191255,1.1099671 0 0 0 -0.45339794,7.1758396 L -6.3065496,4.3809971 A 1.1191255,1.1099671 0 0 0 -6.8492015,4.2724668 Z\"\n         style=\"fill:#326ce5;fill-opacity:1;stroke:none;stroke-width:0;stroke-miterlimit:4;stroke-dasharray:none;stroke-opacity:1\" />\n      <path\n         id=\"path3054-2-9\"\n         d=\"M -6.8523435,3.8176372 A 1.1814304,1.171762 0 0 0 -7.3044284,3.932904 l -6.1787426,2.9512758 a 1.1814304,1.171762 0 0 0 -0.639206,0.794891 l -1.523915,6.6308282 a 1.1814304,1.171762 0 0 0 0.160175,0.89893 1.1814304,1.171762 0 0 0 0.06736,0.09281 l 4.276094,5.317236 a 1.1814304,1.171762 0 0 0 0.92363,0.440858 l 6.8576188,-0.0015 a 1.1814304,1.171762 0 0 0 0.9236308,-0.44011 l 4.2745966,-5.317985 a 1.1814304,1.171762 0 0 0 0.228288,-0.990993 L 0.53894439,7.6775738 A 1.1814304,1.171762 0 0 0 -0.10026101,6.8834313 L -6.2790037,3.9321555 A 1.1814304,1.171762 0 0 0 -6.8523435,3.8176372 Z m 0.00299,0.4550789 a 1.1191255,1.1099671 0 0 1 0.5426517,0.1085303 l 5.85315169,2.7948425 A 1.1191255,1.1099671 0 0 1 0.15197811,7.9290648 L 1.598051,14.21035 a 1.1191255,1.1099671 0 0 1 -0.2163123,0.939348 l -4.0493032,5.037304 a 1.1191255,1.1099671 0 0 1 -0.8749789,0.416906 l -6.4961006,0.0015 a 1.1191255,1.1099671 0 0 1 -0.874979,-0.417652 l -4.0508,-5.036554 a 1.1191255,1.1099671 0 0 1 -0.06362,-0.08832 1.1191255,1.1099671 0 0 1 -0.151942,-0.851028 l 1.443827,-6.2812853 a 1.1191255,1.1099671 0 0 1 0.605524,-0.7529758 l 5.8524036,-2.7963395 a 1.1191255,1.1099671 0 0 1 0.4288819,-0.1085303 z\"\n         style=\"color:#000000;font-style:normal;font-variant:normal;font-weight:normal;font-stretch:normal;font-size:medium;line-height:normal;font-family:Sans;-inkscape-font-specification:Sans;text-indent:0;text-align:start;text-decoration:none;text-decoration-line:none;letter-spacing:normal;word-spacing:normal;text-transform:none;writing-mode:lr-tb;direction:ltr;baseline-shift:baseline;text-anchor:start;display:inline;overflow:visible;visibility:visible;fill:#ffffff;fill-opacity:1;fill-rule:nonzero;stroke:none;stroke-width:0;stroke-miterlimit:4;stroke-dasharray:none;marker:none;enable-background:accumulate\"\n         inkscape:connector-curvature=\"0\" />\n    </g>\n    <g\n       id=\"g3340\"\n       transform=\"translate(-0.65385546,0.63370063)\">\n      <path\n         style=\"fill:#ffffff;fill-rule:evenodd;stroke:none;stroke-width:0.26458332;stroke-linecap:square;stroke-miterlimit:10\"\n         inkscape:connector-curvature=\"0\"\n         d=\"m 10.225062,13.731632 0,0 C 7.7824218,13.847177 5.7050116,11.968386 5.5753417,9.5264634 5.4456516,7.0845405 7.3124018,4.9962905 9.7535318,4.8524795 c 2.4411202,-0.143811 4.5401412,1.71081 4.6980812,4.1510682 l -1.757081,0.1137208 c -0.0954,-1.473818 -1.36311,-2.593935 -2.8374602,-2.50708 -1.47434,0.08686 -2.60178,1.3480761 -2.52346,2.8228991 0.0783,1.4748224 1.333,2.6095384 2.8082502,2.5397534 z\"\n         id=\"path1222\" />\n      <path\n         style=\"fill:#ffffff;fill-rule:evenodd;stroke:none;stroke-width:0.26458332;stroke-linecap:square;stroke-miterlimit:10\"\n         inkscape:connector-curvature=\"0\"\n         d=\"m 11.135574,9.0088015 1.39745,3.4205085 3.2263,-3.4205085 z\"\n         id=\"path1224\" />\n    </g>\n  </g>\n</svg>",
    "entra-id": "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<svg id=\"uuid-f8d4d392-7c12-4bd9-baff-66fbf7814b91\" data-name=\"Layer 1\" xmlns=\"http://www.w3.org/2000/svg\" width=\"18\" height=\"18\" viewBox=\"0 0 18 18\">\n  <path d=\"m3.802,14.032c.388.242,1.033.511,1.715.511.621,0,1.198-.18,1.676-.487,0,0,.001,0,.002-.001l1.805-1.128v4.073c-.286,0-.574-.078-.824-.234l-4.374-2.734Z\" fill=\"#225086\"/>\n  <path d=\"m7.853,1.507L.353,9.967c-.579.654-.428,1.642.323,2.111,0,0,2.776,1.735,3.126,1.954.388.242,1.033.511,1.715.511.621,0,1.198-.18,1.676-.487,0,0,.001,0,.002-.001l1.805-1.128-4.364-2.728,4.365-4.924V1s0,0,0,0c-.424,0-.847.169-1.147.507Z\" fill=\"#6df\"/>\n  <polygon points=\"4.636 10.199 4.688 10.231 9 12.927 9.001 12.927 9.001 12.927 9.001 5.276 9 5.275 4.636 10.199\" fill=\"#cbf8ff\"/>\n  <path d=\"m17.324,12.078c.751-.469.902-1.457.323-2.111l-4.921-5.551c-.397-.185-.842-.291-1.313-.291-.925,0-1.752.399-2.302,1.026l-.109.123h0s4.364,4.924,4.364,4.924h0s0,0,0,0l-4.365,2.728v4.073c.287,0,.573-.078.823-.234l7.5-4.688Z\" fill=\"#074793\"/>\n  <path d=\"m9.001,1v4.275s.109-.123.109-.123c.55-.627,1.377-1.026,2.302-1.026.472,0,.916.107,1.313.291l-2.579-2.909c-.299-.338-.723-.507-1.146-.507Z\" fill=\"#0294e4\"/>\n  <polygon points=\"13.365 10.199 13.365 10.199 13.365 10.199 9.001 5.276 9.001 12.926 13.365 10.199\" fill=\"#96bcc2\"/>\n</svg>",
    "managed-identity": "<svg id=\"uuid-fdd7680e-8ace-441a-8a3a-73410c3b1f21\" xmlns=\"http://www.w3.org/2000/svg\" width=\"18\" height=\"18\" viewBox=\"0 0 18 18\"><defs><linearGradient id=\"uuid-38c07977-ab9a-48eb-a668-cda3102bbd85\" x1=\"7.697\" y1=\"779.168\" x2=\"14.082\" y2=\"786.631\" gradientTransform=\"translate(0 791.516) scale(1 -1)\" gradientUnits=\"userSpaceOnUse\"><stop offset=\"0\" stop-color=\"#225086\" /><stop offset=\"1\" stop-color=\"#0055c5\" /></linearGradient><linearGradient id=\"uuid-aed4a7bc-b380-4c34-b841-2d0f34d24f17\" x1=\"6.364\" y1=\"778.164\" x2=\"6.364\" y2=\"794.412\" gradientTransform=\"translate(0 791.516) scale(1 -1)\" gradientUnits=\"userSpaceOnUse\"><stop offset=\"0\" stop-color=\"#6df\" /><stop offset=\"1\" stop-color=\"#0294e4\" /></linearGradient><linearGradient id=\"uuid-e2a7b7f2-bf16-4a76-ba27-7d149ab8a194\" x1=\"9.001\" y1=\"775.956\" x2=\"9.001\" y2=\"794.845\" gradientTransform=\"translate(0 791.516) scale(1 -1)\" gradientUnits=\"userSpaceOnUse\"><stop offset=\"0\" stop-color=\"#44dbf9\" /><stop offset=\"1\" stop-color=\"#cbf8ff\" /></linearGradient><linearGradient id=\"uuid-c67f3364-071c-41f9-a175-d3de1f837e0a\" x1=\"13.5\" y1=\"774.721\" x2=\"13.5\" y2=\"790.782\" gradientTransform=\"translate(0 791.516) scale(1 -1)\" gradientUnits=\"userSpaceOnUse\"><stop offset=\"0\" stop-color=\"#041642\" /><stop offset=\"1\" stop-color=\"#041642\" stop-opacity=\".25\" /></linearGradient></defs><g><path d=\"m17.647,9.906L10.147,1.445c-.599-.676-1.694-.676-2.294,0L.353,9.906c-.579.654-.428,1.641.323,2.111l7.499,4.688c.5.313,1.148.313,1.648,0l7.499-4.688c.751-.469.902-1.457.323-2.111h0Z\" fill=\"url(#uuid-38c07977-ab9a-48eb-a668-cda3102bbd85)\" stroke-width=\"0\" /><path d=\"m10.148,1.445c-.599-.676-1.694-.676-2.294,0L.354,9.906c-.579.654-.428,1.641.323,2.111,0,0,2.776,1.735,3.126,1.954.388.242,1.033.511,1.715.511.621,0,1.197-.18,1.676-.487,0,0,0,0,.002-.001l1.804-1.128-4.364-2.728,4.474-5.047c.55-.627,1.377-1.026,2.302-1.026.472,0,.917.107,1.314.292l-2.579-2.909v-.002Z\" fill=\"url(#uuid-aed4a7bc-b380-4c34-b841-2d0f34d24f17)\" stroke-width=\"0\" /><polygon points=\"4.636 10.138 4.688 10.17 9.001 12.866 9.001 12.866 13.365 10.138 13.366 10.138 13.365 10.138 9.001 5.214 4.636 10.138\" fill=\"url(#uuid-e2a7b7f2-bf16-4a76-ba27-7d149ab8a194)\" stroke-width=\"0\" /><path d=\"m9.001,16.939c.287,0,.574-.078.824-.234l7.499-4.688c.751-.469.902-1.457.323-2.111L10.148,1.445c-.3-.338-.723-.507-1.147-.507v16.001Z\" fill=\"url(#uuid-c67f3364-071c-41f9-a175-d3de1f837e0a)\" fill-opacity=\".5\" isolation=\"isolate\" opacity=\".5\" stroke-width=\"0\" /></g><g><path id=\"uuid-f6648d86-048a-4f40-a6df-7ce120116a98\" d=\"m16.512,10.831c.464-.458.468-1.206.01-1.67-.003-.003-.006-.006-.01-.01h0l-2.035-2.035c-.461-.461-1.208-.461-1.669,0h0l-2.035,2.035c-.456.467-.456,1.213,0,1.679l1.7,1.7c.061.063.094.147.092.234v3.155c-.003.108.041.213.122.285l.773.773c.095.104.255.112.359.017.006-.005.012-.011.017-.017l.743-.743h0l.448-.448c.058-.059.058-.154,0-.214l-.316-.315c-.067-.059-.074-.162-.014-.23.005-.005.009-.01.014-.014l.316-.316c.059-.063.059-.161,0-.224l-.316-.316c-.065-.054-.073-.15-.019-.215.006-.007.012-.013.019-.019l.316-.326c.058-.059.058-.154,0-.214l-.448-.448v-.163l1.934-1.944Zm-2.87-3.226c.371,0,.672.301.672.672s-.301.672-.672.672-.672-.301-.672-.672h0c0-.371.301-.672.672-.672Z\" fill=\"#ffca00\" stroke-width=\"0\" /><path id=\"uuid-e1697bf4-8e5d-4d62-90c9-6569d79d4944\" d=\"m13.133,16.042h0c.055.057.145.058.201.003.031-.03.047-.072.043-.115v-2.605c.002-.051-.021-.1-.061-.132h0c-.064-.045-.153-.03-.199.034-.02.029-.029.064-.025.098v2.555c-.02.058-.004.122.041.163Z\" fill=\"#ff9300\" isolation=\"isolate\" opacity=\".75\" stroke-width=\"0\" /><rect id=\"uuid-c930d4c2-9f41-48c7-adf7-acbd73af6fbf\" x=\"12.014\" y=\"9.834\" width=\"3.348\" height=\".397\" rx=\".183\" ry=\".183\" fill=\"#ff9300\" isolation=\"isolate\" opacity=\".75\" stroke-width=\"0\" /><rect id=\"uuid-755aaa46-8b89-45f5-9da0-8a42782c5ddd\" x=\"12.014\" y=\"10.475\" width=\"3.348\" height=\".397\" rx=\".183\" ry=\".183\" fill=\"#ff9300\" isolation=\"isolate\" opacity=\".75\" stroke-width=\"0\" /></g></svg>",
    "logic-apps": "<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"18\" height=\"18\" viewBox=\"0 0 18 18\"><defs><linearGradient id=\"ba6b54e9-66d7-42e0-a289-95171eaf47f3\" x1=\"9\" y1=\"1.796\" x2=\"9\" y2=\"6.371\" gradientUnits=\"userSpaceOnUse\"><stop offset=\"0\" stop-color=\"#9cebff\" /><stop offset=\"1\" stop-color=\"#50e6ff\" /></linearGradient><linearGradient id=\"e5c23c93-889c-4cfe-8adf-72bfa2a5b6e4\" x1=\"3.374\" y1=\"12.14\" x2=\"3.374\" y2=\"18.457\" gradientUnits=\"userSpaceOnUse\"><stop offset=\"0.001\" stop-color=\"#b4ec36\" /><stop offset=\"1\" stop-color=\"#86d633\" /></linearGradient><linearGradient id=\"fb46250a-f4a9-418f-b6ae-1a568665f153\" x1=\"14.626\" y1=\"12.14\" x2=\"14.626\" y2=\"18.457\" gradientTransform=\"translate(-0.02 29.273) rotate(-90)\" gradientUnits=\"userSpaceOnUse\"><stop offset=\"0.001\" stop-color=\"#b4ec36\" /><stop offset=\"1\" stop-color=\"#86d633\" /></linearGradient></defs><g id=\"a9693b19-30a4-439f-a536-87fc73c5ba8c\"><g><path d=\"M13.851,9.047H10.939A1.518,1.518,0,0,1,9.421,7.529V4.33H8.579v3.2A1.518,1.518,0,0,1,7.061,9.047H4.149a1.2,1.2,0,0,0-1.2,1.2v2.338h.841V10.244a.355.355,0,0,1,.356-.355H7.061A2.353,2.353,0,0,0,8.8,9.125a.278.278,0,0,1,.408,0,2.353,2.353,0,0,0,1.735.764h2.912a.354.354,0,0,1,.355.355v2.338h.841V10.244A1.2,1.2,0,0,0,13.851,9.047Z\" fill=\"#0078d4\" /><rect x=\"5.626\" y=\"-0.02\" width=\"6.747\" height=\"6.747\" rx=\"0.604\" fill=\"url(#ba6b54e9-66d7-42e0-a289-95171eaf47f3)\" /><rect y=\"11.273\" width=\"6.747\" height=\"6.747\" rx=\"0.604\" fill=\"url(#e5c23c93-889c-4cfe-8adf-72bfa2a5b6e4)\" /><rect x=\"11.253\" y=\"11.273\" width=\"6.747\" height=\"6.747\" rx=\"0.604\" transform=\"translate(29.273 0.02) rotate(90)\" fill=\"url(#fb46250a-f4a9-418f-b6ae-1a568665f153)\" /></g></g></svg>",
    "key-vault": "<svg id=\"bc93169a-24c4-4686-9f37-c7e4f53b3d34\" xmlns=\"http://www.w3.org/2000/svg\" width=\"18\" height=\"18\" viewBox=\"0 0 18 18\"><defs><radialGradient id=\"fb114c93-7c16-4540-899a-0796041629e6\" cx=\"9\" cy=\"9\" r=\"8.5\" gradientUnits=\"userSpaceOnUse\"><stop offset=\"0.18\" stop-color=\"#5ea0ef\" /><stop offset=\"0.56\" stop-color=\"#5c9fee\" /><stop offset=\"0.69\" stop-color=\"#559ced\" /><stop offset=\"0.78\" stop-color=\"#4a97e9\" /><stop offset=\"0.86\" stop-color=\"#3990e4\" /><stop offset=\"0.93\" stop-color=\"#2387de\" /><stop offset=\"0.99\" stop-color=\"#087bd6\" /><stop offset=\"1\" stop-color=\"#0078d4\" /></radialGradient><radialGradient id=\"ec478bd3-5b38-4e7f-b661-11f355578bff\" cx=\"38.95\" cy=\"182.07\" r=\"9.88\" gradientTransform=\"translate(-28.71 -163.24) scale(0.94 0.94)\" gradientUnits=\"userSpaceOnUse\"><stop offset=\"0.27\" stop-color=\"#ffd70f\" /><stop offset=\"0.49\" stop-color=\"#ffcb12\" /><stop offset=\"0.88\" stop-color=\"#feac19\" /><stop offset=\"1\" stop-color=\"#fea11b\" /></radialGradient></defs><title>Icon-security-245</title><path id=\"aacf8311-a317-400f-b613-74bd00da5ce3\" d=\"M9,.5A8.5,8.5,0,1,0,17.5,9,8.51,8.51,0,0,0,9,.5ZM9,16.34A7.34,7.34,0,1,1,16.34,9,7.34,7.34,0,0,1,9,16.34Z\" fill=\"url(#fb114c93-7c16-4540-899a-0796041629e6)\" /><circle cx=\"9\" cy=\"9\" r=\"7.34\" fill=\"#fff\" /><g><path id=\"bd983c41-db73-40ec-a4f4-da1213fc9924\" d=\"M13.44,7.33a1.84,1.84,0,0,0,0-2.59h0L10.29,1.58a1.83,1.83,0,0,0-2.58,0h0L4.56,4.74a1.84,1.84,0,0,0,0,2.59L7.18,10a.51.51,0,0,1,.15.36v4.88a.63.63,0,0,0,.18.44l1.2,1.2a.41.41,0,0,0,.58,0l1.16-1.16h0l.68-.68a.25.25,0,0,0,0-.34l-.49-.49a.27.27,0,0,1,0-.37l.49-.49a.25.25,0,0,0,0-.34l-.49-.49a.27.27,0,0,1,0-.37l.49-.49a.25.25,0,0,0,0-.34l-.68-.69v-.25ZM9,2.35A1,1,0,0,1,9,4.42,1,1,0,1,1,9,2.35Z\" fill=\"url(#ec478bd3-5b38-4e7f-b661-11f355578bff)\" /><path id=\"ad2e7e44-9bfd-4775-8bf4-8ef26a544921\" d=\"M8.18,15.3h0a.23.23,0,0,0,.38-.17v-4a.24.24,0,0,0-.11-.2h0a.22.22,0,0,0-.34.2v4A.28.28,0,0,0,8.18,15.3Z\" fill=\"#ff9300\" opacity=\"0.75\" /><rect id=\"a996fbff-3936-4b24-b407-369336c143ba\" x=\"6.48\" y=\"5.79\" width=\"5.17\" height=\"0.61\" rx=\"0.28\" fill=\"#ff9300\" opacity=\"0.75\" /><rect id=\"bb12d31c-3352-4a18-87dd-a169a4a8721d\" x=\"6.48\" y=\"6.78\" width=\"5.17\" height=\"0.61\" rx=\"0.28\" fill=\"#ff9300\" opacity=\"0.75\" /></g></svg>",
    "network-security-group": "<svg id=\"b75943ba-1a3f-485d-b45d-3fee00ed7e5e\" xmlns=\"http://www.w3.org/2000/svg\" width=\"18\" height=\"18\" viewBox=\"0 0 18 18\"><defs><linearGradient id=\"fe5ce43f-2823-4617-bb54-57df9e778372\" x1=\"9.01\" y1=\"0.75\" x2=\"9.01\" y2=\"17.25\" gradientUnits=\"userSpaceOnUse\"><stop offset=\"0\" stop-color=\"#5ea0ef\" /><stop offset=\"0.18\" stop-color=\"#559cec\" /><stop offset=\"0.47\" stop-color=\"#3c91e5\" /><stop offset=\"0.84\" stop-color=\"#1380da\" /><stop offset=\"1\" stop-color=\"#0078d4\" /></linearGradient></defs><title>Icon-networking-67</title><path d=\"M16.36,8.4c0,4.84-5.85,8.74-7.12,9.53a.46.46,0,0,1-.48,0c-1.27-.79-7.12-4.69-7.12-9.53V2.58a.46.46,0,0,1,.45-.46C6.64,2,5.59,0,9,0s2.36,2,6.91,2.12a.46.46,0,0,1,.45.46Z\" fill=\"#0078d4\" /><path d=\"M15.75,8.45c0,4.44-5.36,8-6.53,8.74a.43.43,0,0,1-.44,0c-1.17-.72-6.53-4.3-6.53-8.74V3.11a.42.42,0,0,1,.41-.42C6.83,2.58,5.87.75,9,.75s2.17,1.83,6.34,1.94a.42.42,0,0,1,.41.42Z\" fill=\"#6bb9f2\" /><path d=\"M9,9V.75c3.13,0,2.17,1.83,6.34,1.94a.43.43,0,0,1,.41.43V8.46a4.89,4.89,0,0,1,0,.54ZM9,9H2.28c.4,4.18,5.38,7.5,6.5,8.19a.39.39,0,0,0,.18.06H9Z\" fill=\"url(#fe5ce43f-2823-4617-bb54-57df9e778372)\" /><path d=\"M2.66,2.69C6.83,2.58,5.87.75,9,.75V9H2.28a4.89,4.89,0,0,1,0-.54V3.12A.43.43,0,0,1,2.66,2.69Z\" fill=\"#50e6ff\" /><path d=\"M15.72,9H9v8.25H9a.39.39,0,0,0,.18-.06C10.34,16.5,15.32,13.18,15.72,9Z\" fill=\"#50e6ff\" /></svg>",
    "virtual-machine": "<svg id=\"fd454f1c-5506-44b8-874e-8814b8b2f70b\" xmlns=\"http://www.w3.org/2000/svg\" width=\"18\" height=\"18\" viewBox=\"0 0 18 18\"><defs><linearGradient id=\"f34d9569-2bd0-4002-8f16-3d01d8106cb5\" x1=\"8.88\" y1=\"12.21\" x2=\"8.88\" y2=\"0.21\" gradientUnits=\"userSpaceOnUse\"><stop offset=\"0\" stop-color=\"#0078d4\" /><stop offset=\"0.82\" stop-color=\"#5ea0ef\" /></linearGradient><linearGradient id=\"bdb45a0b-eb58-4970-a60a-fb2ce314f866\" x1=\"8.88\" y1=\"16.84\" x2=\"8.88\" y2=\"12.21\" gradientUnits=\"userSpaceOnUse\"><stop offset=\"0.15\" stop-color=\"#ccc\" /><stop offset=\"1\" stop-color=\"#707070\" /></linearGradient></defs><title>Icon-compute-21</title><rect x=\"-0.12\" y=\"0.21\" width=\"18\" height=\"12\" rx=\"0.6\" fill=\"url(#f34d9569-2bd0-4002-8f16-3d01d8106cb5)\" /><polygon points=\"11.88 4.46 11.88 7.95 8.88 9.71 8.88 6.21 11.88 4.46\" fill=\"#50e6ff\" /><polygon points=\"11.88 4.46 8.88 6.22 5.88 4.46 8.88 2.71 11.88 4.46\" fill=\"#c3f1ff\" /><polygon points=\"8.88 6.22 8.88 9.71 5.88 7.95 5.88 4.46 8.88 6.22\" fill=\"#9cebff\" /><polygon points=\"5.88 7.95 8.88 6.21 8.88 9.71 5.88 7.95\" fill=\"#c3f1ff\" /><polygon points=\"11.88 7.95 8.88 6.21 8.88 9.71 11.88 7.95\" fill=\"#9cebff\" /><path d=\"M12.49,15.84c-1.78-.28-1.85-1.56-1.85-3.63H7.11c0,2.07-.06,3.35-1.84,3.63a1,1,0,0,0-.89,1h9A1,1,0,0,0,12.49,15.84Z\" fill=\"url(#bdb45a0b-eb58-4970-a60a-fb2ce314f866)\" /></svg>",
    "resource-graph": "<svg id=\"a5043521-e54b-4e71-96d7-f0f67d7a7413\" xmlns=\"http://www.w3.org/2000/svg\" width=\"18\" height=\"18\" viewBox=\"0 0 18 18\"><defs><linearGradient id=\"aaf70b12-8383-43d3-8674-d08878f903d1\" x1=\"2.63\" y1=\"5.99\" x2=\"2.63\" y2=\"1.75\" gradientUnits=\"userSpaceOnUse\"><stop offset=\"0\" stop-color=\"#773adc\" /><stop offset=\"1\" stop-color=\"#b77af4\" /></linearGradient><linearGradient id=\"ac810344-4e2d-4dad-99ba-9567b44e7523\" x1=\"14.76\" y1=\"6.31\" x2=\"14.76\" y2=\"0.85\" gradientUnits=\"userSpaceOnUse\"><stop offset=\"0\" stop-color=\"#773adc\" /><stop offset=\"1\" stop-color=\"#b77af4\" /></linearGradient><linearGradient id=\"b4b36432-ae36-466e-9abd-a30eb14585d3\" x1=\"11.92\" y1=\"17.27\" x2=\"11.92\" y2=\"7.71\" gradientUnits=\"userSpaceOnUse\"><stop offset=\"0\" stop-color=\"#773adc\" /><stop offset=\"1\" stop-color=\"#b77af4\" /></linearGradient></defs><path d=\"M11.56,14.24,1.79,4.35A.77.77,0,0,1,2.34,3H14.76V4.58H4.19l8.47,8.58Z\" fill=\"#b796f9\" /><ellipse cx=\"2.63\" cy=\"3.87\" rx=\"2.13\" ry=\"2.12\" fill=\"url(#aaf70b12-8383-43d3-8674-d08878f903d1)\" /><ellipse cx=\"14.76\" cy=\"3.58\" rx=\"2.74\" ry=\"2.73\" fill=\"url(#ac810344-4e2d-4dad-99ba-9567b44e7523)\" /><ellipse cx=\"11.92\" cy=\"13.69\" rx=\"3.47\" ry=\"3.46\" fill=\"url(#b4b36432-ae36-466e-9abd-a30eb14585d3)\" /></svg>",
  });
  // Drawings of FDAI for things without an official icon. A firewall of an unknown product gets this one,
  // because only a firewall that Azure itself reports as Azure Firewall may carry that icon.
  const OWN_ICONS = Object.freeze({
    "any-firewall": '<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24"><rect x="1" y="1" width="22" height="22" rx="5" fill="#5b6b86"/><g fill="none" stroke="#fff" stroke-width="1.7" stroke-linecap="round" stroke-linejoin="round"><path d="M5 6h14v12H5zM5 10h14M5 14h14M12 6v4M8.500 10v4M15.500 10v4M12 14v4"/></g></svg>',
  });
  // Neutral line symbols for things that are not an Azure service in the icon set.
  const SYMBOLS = {
    box: '<path d="M12 3 20 7.5v9L12 21 4 16.5v-9zM4 7.5l8 4.5 8-4.5M12 12v9"/>',
    globe: '<circle cx="12" cy="12" r="9"/><path d="M3 12h18M12 3c3 3 3 15 0 18M12 3c-3 3-3 15 0 18"/>',
    shield: '<path d="M12 3 20 6v6c0 5-3.5 7.5-8 9-4.500-1.500-8-4-8-9V6zM8.500 12l2.500 2.500 4.500-5"/>',
  };
  const INK = "#1f2937", MUTED = "#64748b", LINE = "#64748b", INTERNET = "#d9480f", AZURE = "#2f7ed8", GRANT = "#7c3aed", SOFT = "#cbd5e1";
  const esc = value => String(value ?? "").replace(/[\x00-\x1F]/g, " ")
    .replace(/&/g, "&amp;").replace(/</g, "&lt;").replace(/>/g, "&gt;").replace(/"/g, "&quot;");

  function textWidth(value, size) {
    let units = 0;
    for (const ch of String(value)) units += ch.charCodeAt(0) > 0x2000 ? 1 : /[A-Z@%&mwMW]/.test(ch) ? 0.72 : /[\s.,:;|fijlrt\/()'-]/.test(ch) ? 0.36 : 0.57;
    return units * size;
  }
  function label(x, y, value, { size = 11, weight = 400, fill = INK, max = 0, anchor = "start", middle = false } = {}) {
    const full = String(value ?? "");
    let shown = full;
    if (max && middle && textWidth(full, size) > max) {
      // The end of a resource name tells it from its neighbours, so the cut goes into the middle.
      let keep = full.length - 1;
      do shown = `${full.slice(0, Math.floor(keep / 2))}…${full.slice(full.length - Math.ceil(keep / 2))}`; while (--keep > 2 && textWidth(shown, size) > max);
    } else if (max && textWidth(full, size) > max) {
      while (shown && textWidth(`${shown}…`, size) > max) shown = shown.slice(0, -1);
      shown = `${shown.trimEnd()}…`;
    }
    const tip = shown === full ? "" : `<title>${esc(full)}</title>`;
    return `<text x="${x}" y="${y}" font-size="${size}" font-weight="${weight}" fill="${fill}" text-anchor="${anchor}">${tip}${esc(shown)}</text>`;
  }
  function icon(name, x, y, size) {
    const drawing = ICONS[name] || OWN_ICONS[name];
    if (drawing) return `<image x="${x}" y="${y}" width="${size}" height="${size}" href="data:image/svg+xml,${encodeURIComponent(drawing)}"/>`;
    return `<svg x="${x}" y="${y}" width="${size}" height="${size}" viewBox="0 0 24 24" fill="none" stroke="#475569" stroke-width="1.6" stroke-linecap="round" stroke-linejoin="round">${SYMBOLS[name] || SYMBOLS.globe}</svg>`;
  }
  function frame(x, y, w, h, { title, sub, iconName, stroke = LINE, dash = "", fill = "none" }) {
    const left = iconName ? 38 : 14;
    return `<rect x="${x}" y="${y}" width="${w}" height="${h}" rx="6" fill="${fill}" stroke="${stroke}" stroke-width="1.3"${dash ? ` stroke-dasharray="${dash}"` : ""}/>` +
      (iconName ? icon(iconName, x + 11, y + 9, 20) : "") +
      label(x + left, y + 19, title, { size: 12.5, weight: 700, max: w - left - 8 }) +
      (sub ? label(x + left, y + 34, sub, { size: 10.5, fill: MUTED, max: w - left - 8 }) : "");
  }
  function node(x, y, w, h, { title, lines = [], iconName, optional = false, stroke = LINE }) {
    const shown = lines.filter(Boolean);
    const top = y + h / 2 - (shown.length * 14) / 2 + 4;
    return `<rect x="${x}" y="${y}" width="${w}" height="${h}" rx="8" fill="#ffffff" stroke="${stroke}" stroke-width="1.3"${optional ? ' stroke-dasharray="4 3"' : ""}/>` +
      icon(iconName, x + 11, y + h / 2 - 14, 28) +
      label(x + 49, top, title, { size: 12, weight: 700, max: w - 57 }) +
      shown.map((line, i) => label(x + 49, top + 15 + i * 14, line, { size: 10.5, fill: MUTED, max: w - 57 })).join("");
  }
  function arrow(points, internet = false) {
    const d = points.map(([x, y], i) => `${i ? "L" : "M"}${x} ${y}`).join("");
    return `<path d="${d}" fill="none" stroke="${internet ? INTERNET : LINE}" stroke-width="1.7"${internet ? ' stroke-dasharray="6 4"' : ""} marker-end="url(#fdai-arrow-${internet ? "internet" : "private"})"/>`;
  }

  function grant(points, head = true) {
    const d = points.map(([x, y], i) => `${i ? "L" : "M"}${x} ${y}`).join("");
    return `<path d="${d}" fill="none" stroke="${GRANT}" stroke-width="1.6" stroke-dasharray="2 3"${head ? ' marker-end="url(#fdai-arrow-grant)"' : ""}/>`;
  }
  function card(x, y, w, h, { title, lines, stroke }) {
    return `<rect x="${x}" y="${y}" width="${w}" height="${h}" rx="6" fill="#ffffff" stroke="${stroke}" stroke-width="1.4"/>` +
      label(x + 10, y + 19, title, { size: 12, weight: 700, max: w - 16 }) +
      lines.map((line, i) => label(x + 10, y + 37 + i * 15, line, { size: 10.5, fill: MUTED, max: w - 16 })).join("");
  }

  const list = value => (Array.isArray(value) ? value : []);

  /** Addresses that the running system calls. Hosts that only the setup needs are drawn apart. */
  function internetTargets(wl, t) {
    const rules = list(wl.rules).filter(r => r.direction === "outbound");
    const clean = host => String(host || "").replace(/<[^>]+>/g, "*").replace(/^https?:\/\//, "").replace(/ \(.*\)$/, "");
    const hosts = id => list(rules.find(r => r.id === id)?.fqdns).map(clean).filter(Boolean);
    const items = [];
    const push = (title, iconName, lines, optional = false) => {
      const shown = lines.filter(Boolean).slice(0, 2);
      if (shown.length) items.push({ title, iconName, optional, lines: optional ? [`${shown[0]} (${t("선택", "optional")})`] : shown });
    };
    const entra = [...hosts("runtime-entra-oidc"), ...hosts("hub-entra-auth")];
    push("Microsoft Entra ID", "entra-id", entra);
    const [arm, ...monitor] = hosts("runtime-arm-monitor");
    push("Azure Resource Manager", "resource-groups", arm ? [arm, t("관측 · 비용 · 보안 조회", "Inventory, cost, security")] : []);
    push("Azure Monitor", "monitor", [monitor[0], monitor[1]]);
    push(t("Microsoft 이미지 (MCR)", "Microsoft images (MCR)"), "container-registry", hosts("aca-platform-mcr"));
    push(t("AKS 노드 이미지 · 업데이트", "AKS node images, updates"), "container-registry", hosts("aks-node-os-images"));
    push(t("AKS 관리 플레인", "AKS control plane"), "kubernetes-services", hosts("aks-node-control-plane-tunnel").slice(0, 1));
    push("Release Hub", "box", hosts("hub-release-hub").flatMap(host => [host, t("서명된 릴리스 조회", "Signed release catalog")]));
    push("Azure OpenAI", "azure-openai", hosts("optional-ai-provider"), true);
    return { items, release: hosts("deploy-host-release-hub")[0] || "" };
  }

  const EDITIONS = {
    "lite-observe-alert": ["Lite", "Lite"], "standard-sre": ["표준 SRE", "Standard SRE"], "full-enterprise": ["풀 엔터프라이즈", "Full Enterprise"],
    "role-sre-agent": ["SRE 에이전트", "SRE Agent"], "role-change-management": ["변경 관리", "Change Management"],
    "role-security-watch": ["보안 감시", "Security Watch"], "role-finops-cost": ["FinOps · 비용", "FinOps & Cost"],
  };
  /** The scope that receives the read roles. It bounds what FDAI can read, not what it observes. */
  function readScopeText(read, t) {
    const names = list(read.observe_resource_groups);
    if (read.observe_scope === "selected") {
      const targets = list(read.observe_targets);
      const groups = targets.filter(target => target.includes("/")).length;
      const subs = targets.length - groups;
      return [
        subs ? t(`선택한 구독 ${subs}개 전체`, `${subs} selected subscription${subs > 1 ? "s" : ""}`) : "",
        groups ? t(`리소스 그룹 ${groups}개`, `${groups} resource group${groups > 1 ? "s" : ""}`) : "",
      ].filter(Boolean).join(" · ");
    }
    if (read.observe_scope === "subscription") return t("설치 구독만", "Installation subscription only");
    if (read.observe_scope === "rg") {
      return names.length ? `${t(`그룹 ${names.length}개`, `${names.length} RG${names.length > 1 ? "s" : ""}`)}: ${names.join(", ")}` : t("FDAI 리소스 그룹만", "FDAI resource group only");
    }
    return read.observe_management_group
      ? `${t("관리 그룹", "MG")} ${read.observe_management_group}` : t("기본값: 루트 관리 그룹", "Default: root management group");
  }

  // fdai-ignore: fdai.js.inner-html reason=every part comes from label, icon, frame, node or arrow, and label escapes
  function networkDiagramSvg(wl, { isKo = false, plain = String, nextHop = null } = {}) {
    if (!wl || !Array.isArray(wl.rules)) return "";
    const t = (ko, en) => (isKo ? ko : en);
    const aks = wl.runtime_platform === "aks";
    const hubOnly = wl.install_target === "lifecycle-hub";
    // The AKS workloads have fixed names, so the server plans no names for them.
    const names = {
      ...(aks ? { ca_console: "fdai-console-v1", ca_operator: "fdai-operator-service", ca_core: "fdai-core-control-plane", ca_postgres: "fdai-postgres" } : {}),
      ...wl.resource_names,
    };
    const plan = wl.subnet_plan || {};
    const egress = wl.egress || {};
    const internal = wl.console_ingress === "internal";
    const lite = (wl.edition || "lite-observe-alert") === "lite-observe-alert";
    const subnet = key => list(plan.subnets).find(s => s.key === key);
    const appSubnet = subnet(aks ? "subnet_aks" : "subnet_aca");
    const peSubnet = subnet("subnet_pe");
    const endpoints = list(wl.private_endpoints);
    const privateApi = endpoints.some(pe => pe.key === "aks_private_api");
    const ingressIp = list(endpoints.find(pe => pe.key === "aca_private_ingress")?.assigned_ips).join(", ");
    const out = [];
    const add = (...parts) => out.push(...parts);

    // ---- Positions. The tenant row is on top, then the resource group with its identities.
    const rgX = 176, envX = 224, envW = 268, rowH = 58, pitch = 76;
    const peX = 536, peW = 206, svcX = 782, svcW = 272, svcPitch = 88, svcH = 68;
    const rgRight = svcX + svcW + 16;
    const topY = 12, tenantH = 154, rgY = topY + tenantH + 14, idY = rgY + 44;
    const vnetY = hubOnly ? idY : idY + 108;
    const subnetY = vnetY + 44, envY = subnetY + 46;
    const boxX = envX + 14, boxW = envW - 28, mid = boxX + boxW / 2;

    // ---- Workload column: load balancer, then the apps from top to bottom.
    const kind = aks ? "deploy" : "container-apps";
    const inside = t("내부 전용", "Internal only");
    const lbTitle = internal ? t("내부 Load Balancer", "Internal load balancer") : t("공용 Load Balancer", "Public load balancer");
    const apps = hubOnly
      ? [{ title: "Lifecycle Hub", lines: [names.hub_app, "TCP 443 → 8080"], iconName: kind }]
      : [
        { title: t("콘솔 웹", "Console web"), lines: [names.ca_console, "TCP 443 → 5290"], iconName: kind },
        { title: t("오퍼레이터 API", "Operator API"), lines: [names.ca_operator, `${inside} · 8010`], iconName: kind },
        { title: t("코어 컨트롤 플레인", "Core control plane"), lines: [names.ca_core, `${inside} · 8014`], iconName: kind },
      ];
    if (!hubOnly && wl.database_placement !== "postgres-flex") {
      apps.push({ title: "PostgreSQL 16", lines: [names.ca_postgres, `${inside} · 5432 · pgvector`], iconName: "postgresql" });
    }
    const rowY = i => envY + 48 + i * pitch;
    const envBottom = rowY(apps.length) + rowH + 16;

    // ---- Services column: Private Endpoints on the left, the resource they open on the right.
    const pes = endpoints.filter(pe => (pe.kind || "private-endpoint") === "private-endpoint");
    const open = t("공용 엔드포인트", "Public endpoint");
    const resourceFor = {
      pe_file: { iconName: "storage-account", title: "Azure Files", note: hubOnly ? t("Hub 상태", "Hub state") : t("PostgreSQL 데이터", "PostgreSQL data") },
      pe_acr: { iconName: "container-registry", title: "Container Registry", note: "Premium" },
      pe_key_vault: { iconName: "key-vault", title: "Key Vault", note: t("비밀값 보관", "App secrets") },
      pe_ai: { iconName: "azure-openai", title: "Azure OpenAI", note: t("AI 채팅 모델", "AI chat model") },
      pe_postgres: { iconName: "postgresql", title: "PostgreSQL Flexible Server", note: "pgvector" },
    };
    const services = pes.map(pe => ({
      ...(resourceFor[pe.key] || { iconName: "globe", title: isKo ? pe.target_type_ko || pe.target_type : pe.target_type, note: "" }),
      name: pe.target_resource, pe,
    }));
    const addPublic = (key, name, note) => {
      if (!hubOnly && name && !services.some(s => s.pe?.key === key)) services.push({ ...resourceFor[key], name, note });
    };
    addPublic("pe_acr", names.acr, open);
    addPublic("pe_key_vault", names.key_vault, t("공용 엔드포인트 · RBAC", "Public endpoint, RBAC"));
    if (wl.database_placement === "postgres-flex") addPublic("pe_postgres", names.postgres, open);
    const zones = [...new Set(endpoints.map(pe => String(pe.dns_zone || "").replace(/<[^>]+>/g, "*")).filter(Boolean))];
    const hubName = String(egress.hub_vnet_id || "").split("/").pop();
    const hubLinked = !hubOnly && hubName && zones.length && (aks ? privateApi : internal) && wl.private_dns_mode !== "existing";
    const extras = [];
    if (zones.length) extras.push({ iconName: "dns-zones", title: t("Private DNS 영역", "Private DNS zones"), lines: [...zones, hubLinked ? t(`${aks ? "AKS" : "콘솔"} 영역은 허브 VNet에도 연결`, `${aks ? "AKS" : "Console"} zone also links to the hub`) : ""] });
    if (names.log_analytics) extras.push({ iconName: "monitor", title: "Log Analytics · App Insights", lines: [names.log_analytics, names.app_insights, t("아웃바운드 경로로 수집", "Collected over the outbound path")] });
    const svcTop = subnetY + 50;
    let cursor = svcTop + services.length * svcPitch;
    const extraRows = extras.map(item => {
      const h = Math.max(svcH, 36 + item.lines.filter(Boolean).length * 14);
      const row = { ...item, y: cursor, h };
      cursor += h + 16;
      return row;
    });
    const laneH = 58, laneTop = Math.max(envBottom + 24, cursor), laneY = laneTop + laneH / 2;
    const vnetBottom = laneTop + laneH + 32, rgBottom = vnetBottom + 14;
    const setupY = rgBottom + 14, setupH = 56, bottom = setupY + setupH + 12;

    // ---- Tenant: sign-in, and the three scopes that are easy to confuse.
    const cardY = topY + 54, cardH = 84;
    add(frame(rgX, topY, 254, tenantH, { title: t("Microsoft Entra 테넌트", "Microsoft Entra tenant"), iconName: "entra-id", stroke: GRANT, dash: "8 4", fill: "#fbfaff" }));
    add(node(rgX + 12, cardY, 230, cardH, {
      title: t("Entra ID 앱 등록", "Entra ID app"), iconName: "entra-id",
      lines: hubOnly ? [t("운영자 로그인 (OIDC)", "Operator sign-in (OIDC)")] : [t("콘솔 로그인 (OIDC)", "Console sign-in (OIDC)"), t("사람의 권한은 앱 역할로 구분", "App roles set user access")],
    }));
    if (!hubOnly) {
      const read = wl.read_access || {};
      const scopeX = rgX + 266;
      add(frame(scopeX, topY, rgRight - scopeX, tenantH, {
        title: t("관측할 Azure 구독", "Azure subscriptions to observe"), sub: t("리소스 그룹 · 구독 · 관리 그룹 (Azure RBAC)", "Resource groups, subscriptions, management groups (Azure RBAC)"),
        iconName: "resource-graph", stroke: GRANT, dash: "8 4", fill: "#fbfaff",
      }));
      add(card(scopeX + 12, cardY, 192, cardH, {
        title: t("① 읽기 권한 (설치 때)", "① Read access (setup)"), stroke: GRANT,
        lines: [t("읽을 수 있는 최대 범위", "The most FDAI can read"), readScopeText(read, t), t("읽기 역할만 부여", "Read roles only")],
      }));
      add(card(scopeX + 220, cardY, 190, cardH, {
        title: t("② 관제 범위 (콘솔 설정)", "② Monitoring scope"), stroke: AZURE,
        lines: [t("①에서 실제로 관측할 대상", "What FDAI observes within ①"), t("처음에는 읽을 수 있는 전체", "Starts with all it can read"), t("바꿔도 Azure 권한은 그대로", "Never changes Azure roles")],
      }));
      add(card(scopeX + 426, cardY, 190, cardH, lite ? {
        title: t("③ 조치 범위: 없음", "③ Action scope: none"), stroke: MUTED,
        lines: [t("변경 역할을 부여하지 않음", "No change role granted"), t("Lite는 관측과 알림만", "Lite observes and alerts"), t("①·②가 넓어도 그대로", "Even if ① and ② are wide")],
      } : {
        title: t("③ 조치 범위: 별도", "③ Action scope: separate"), stroke: MUTED,
        lines: [t("설치 때 부여하지 않음", "Not granted by setup"), t("변경 역할은 따로 승인", "Change roles need approval"), t("①·②가 넓어도 그대로", "Even if ① and ② are wide")],
      }));
      add(arrow([[scopeX + 204, cardY + cardH / 2], [scopeX + 217, cardY + cardH / 2]]));
    }

    // ---- Resource group and identities.
    add(frame(rgX, rgY, rgRight - rgX, rgBottom - rgY, {
      title: `${t("리소스 그룹", "Resource group")} ${wl.resource_group || ""}`, sub: wl.region || "", iconName: "resource-groups", stroke: AZURE, dash: "8 4",
    }));
    if (!hubOnly) {
      add(`<rect x="${rgX + 14}" y="${idY}" width="${rgRight - rgX - 28}" height="94" rx="6" fill="#f8f5ff" stroke="#ddd6fe"/>`);
      add(label(rgX + 26, idY + 17, t("Managed Identity · 비밀번호 없이 쓰는 앱별 최소 권한", "Managed identities: least privilege per app, no passwords"), { size: 11.5, weight: 700 }));
      const secrets = t("Key Vault 비밀 읽기", "Key Vault: own secrets");
      const idX = i => rgX + 24 + i * 210;
      [
        [t("콘솔 웹", "Console web"), t("이미지 pull · 로그 읽기", "Image pull, log read"), secrets],
        [t("오퍼레이터 API", "Operator API"), t("이미지 pull", "Image pull"), secrets],
        [t("코어 컨트롤 플레인", "Core control plane"), t("이미지 pull · ① 읽기 역할", "Image pull, ① roles"), secrets],
        [t("조회용 ID (최대 20개)", "Reader pool (max. 20)"), "id-fdai-arg-reader-00 ~", t("① Reader만 · 조회 분산용", "① Reader only")],
      ].forEach(([title, ...lines], i) => add(node(idX(i), idY + 26, 202, 60, { title, lines, iconName: "managed-identity" })));
      const coreX = idX(2) + 101, poolX = idX(3) + 101, grantX = rgX + 372, grantY = rgY + 26;
      add(grant([[coreX, idY + 26], [coreX, grantY], [grantX, grantY], [grantX, cardY + cardH + 3]]), grant([[poolX, idY + 26], [poolX, grantY], [coreX, grantY]], false));
      add(label((coreX + poolX) / 2, grantY - 7, t("읽기 역할 부여 (변경 권한 없음)", "Read roles only, no change role"), { size: 10.5, fill: GRANT, anchor: "middle", weight: 700 }));
    }

    // ---- Network frames.
    const nsg = (right, y) => icon("network-security-group", right - 48, y + 25, 14) + label(right - 31, y + 36, "NSG", { size: 10, fill: MUTED });
    if (plan.vnet_enabled === true) {
      const vnetRight = pes.length ? peX + peW + 14 : envX + envW + 30;
      add(frame(rgX + 14, vnetY, vnetRight - rgX - 14, vnetBottom - vnetY, {
        title: `VNet ${plan.vnet_name || ""}`, sub: [plain(plan.vnet_cidr || ""), hubName ? `${t("피어링", "Peering")}: ${hubName}` : ""].filter(Boolean).join(" · "),
        iconName: "virtual-network", stroke: AZURE, dash: "4 3",
      }));
    }
    if (appSubnet) {
      add(frame(envX - 12, subnetY, envW + 24, vnetBottom - 16 - subnetY, { title: appSubnet.name, sub: plain(appSubnet.cidr), iconName: "subnet" }), nsg(envX + envW + 12, subnetY));
    }
    if (pes.length && peSubnet) {
      add(frame(peX - 10, subnetY, peW + 20, 48 + services.filter(s => s.pe).length * svcPitch - 8, { title: peSubnet.name, sub: plain(peSubnet.cidr), iconName: "subnet" }), nsg(peX + peW + 10, subnetY));
    }
    add(frame(envX, envY, envW, envBottom - envY, {
      title: aks ? "Azure Kubernetes Service" : t("Azure Container Apps 환경", "Azure Container Apps environment"),
      sub: aks ? [privateApi ? t("비공개 API", "Private API") : t("공용 API", "Public API"), names.aks_cluster].filter(Boolean).join(" · ") : names.aca_env,
      iconName: aks ? "kubernetes-services" : "container-apps", stroke: SOFT, fill: "#eef4fb",
    }));

    // ---- Operator and ingress.
    const lbY = rowY(0) + rowH / 2;
    add(icon("users", 60, lbY - 20, 40));
    add(label(80, lbY + 38, t("운영자 브라우저", "Operator browser"), { size: 12, weight: 700, anchor: "middle", max: 140 }));
    const cidrs = String(wl.console_allowed_cidrs || "");
    const clientNote = internal
      ? [t("VPN · Bastion", "VPN or Bastion"), t("또는 피어링된 VNet", "or a peered VNet")]
      : [t("공용 인터넷", "Public internet"), cidrs ? `${t("허용", "Allowed")} ${cidrs}` : ""].filter(Boolean);
    clientNote.forEach((line, i) => add(label(80, lbY + 54 + i * 14, line, { size: 10.5, fill: MUTED, anchor: "middle", max: 140 })));
    add(arrow([[80, lbY - 25], [80, cardY + cardH / 2], [rgX + 9, cardY + cardH / 2]], true));
    add(label(88, cardY + cardH / 2 - 8, t("Entra 로그인", "Entra sign-in"), { size: 10.5, fill: INTERNET }));
    add(arrow([[104, lbY], [boxX - 3, lbY]], !internal));
    add(label(138, lbY - 7, "HTTPS 443", { size: 10, fill: internal ? MUTED : INTERNET, anchor: "middle" }));
    add(node(boxX, rowY(0), boxW, rowH, {
      title: lbTitle, iconName: "load-balancer", stroke: internal ? LINE : INTERNET,
      lines: [internal ? (ingressIp || t("사설 IP · 공인 IP 없음", "Private IP, no public IP")) : t("공인 IP · TCP 443", "Public IP, TCP 443")],
    }));
    apps.forEach((app, i) => {
      add(arrow([[mid, rowY(i) + rowH], [mid, rowY(i + 1) - 3]]));
      add(node(boxX, rowY(i + 1), boxW, rowH, app));
    });

    // ---- Private Endpoints and resources.
    services.forEach((service, i) => {
      const y = svcTop + i * svcPitch, cy = y + svcH / 2;
      if (service.pe) {
        const count = service.pe.ip_count || 1;
        const ips = list(service.pe.assigned_ips).join(", ") || t(`사설 IP ${count}개`, `${count} private IP${count > 1 ? "s" : ""}`);
        add(arrow([[envX + envW, cy], [peX - 3, cy]]));
        add(node(peX, y, peW, svcH, { title: "Private Endpoint", lines: [service.pe.pe_name, [String(service.pe.ports || "").replace(/ *(->|\().*/, ""), ips].filter(Boolean).join(" · ")], iconName: "private-endpoint" }));
        add(arrow([[peX + peW, cy], [svcX - 3, cy]]));
      } else {
        add(arrow([[envX + envW, cy], [svcX - 3, cy]], true));
      }
      const access = service.pe?.public_access_disabled ? t("공용 접근 차단", "Public access off") : "";
      add(node(svcX, y, svcW, svcH, { title: service.title, lines: [service.name, [service.note, access].filter(Boolean).join(" · ")], iconName: service.iconName }));
    });
    extraRows.forEach(item => add(node(svcX, item.y, svcW, item.h, item)));

    // ---- Outbound lane.
    const udr = egress.mode === "udr", nat = egress.mode === "nat";
    const lane = udr
      ? { title: t("경로 테이블 (UDR)", "Route table (UDR)"), lines: [`0.0.0.0/0 → ${egress.next_hop_ip || t("허브 다음 홉", "hub next hop")}`], iconName: "route-table" }
      : nat
        ? { title: "NAT Gateway", lines: [t("모든 아웃바운드", "All outbound traffic")], iconName: "nat" }
        : { title: egress.mode === "existing" ? t("기존 아웃바운드 구성", "Existing outbound setup") : t("Azure 기본 아웃바운드", "Azure default outbound"), lines: [t("Azure가 관리하는 공인 IP", "Public IP managed by Azure")], iconName: "public-ip" };
    add(node(boxX, laneTop, boxW, laneH, lane));
    const farX = rgRight + 48;
    let internetX = farX, exit;
    if (udr) {
      const hubW = 232, hubNodeX = farX + 14, hubNodeW = hubW - 28;
      const firewall = nextHop?.kind === "firewall", balancer = Boolean(nextHop) && !firewall;
      const vnetId = String(egress.hub_vnet_id || "").split("/");
      add(frame(farX, topY, hubW, rgBottom - topY, {
        title: hubName ? `${t("허브", "Hub")} ${hubName}` : t("허브 VNet (선택 필요)", "Hub VNet (not selected yet)"),
        sub: vnetId[2] ? `${t("구독", "Subscription")} ${vnetId[2].slice(0, 8)}…` : "", iconName: "virtual-network", stroke: MUTED, dash: "6 4", fill: "#fafafa",
      }));
      add(node(hubNodeX, laneTop, hubNodeW, laneH, {
        title: firewall ? "Azure Firewall" : balancer ? t("내부 Load Balancer", "Internal load balancer") : t("방화벽", "Firewall"),
        lines: [egress.next_hop_ip || t("선택 필요", "Not selected yet"), nextHop?.name],
        iconName: firewall ? "firewall" : balancer ? "load-balancer" : "any-firewall",
      }));
      add(arrow([[boxX + boxW, laneY], [hubNodeX - 3, laneY]]));
      add(label(svcX + svcW / 2, laneY - 8, t("VNet 피어링 · 공인 IP 없음", "VNet peering, no public IP"), { size: 10.5, fill: MUTED, anchor: "middle" }));
      internetX = farX + hubW + 48;
      if (!balancer) {
        exit = [hubNodeX + hubNodeW, laneY];
      } else {
        const fwY = laneTop - 118;
        add(arrow([[hubNodeX + hubNodeW / 2, laneTop], [hubNodeX + hubNodeW / 2, fwY + laneH + 3]]));
        add(node(hubNodeX, fwY, hubNodeW, laneH, { title: t("방화벽", "Firewall"), lines: [t("허브 관리자가 운영", "Run by the hub team")], iconName: "any-firewall", optional: true }));
        exit = [hubNodeX + hubNodeW, fwY + laneH / 2];
      }
    } else {
      exit = [boxX + boxW, laneY];
      if (nat) {
        add(arrow([[boxX + boxW, laneY], [peX - 3, laneY]]));
        add(node(peX, laneTop, peW, laneH, { title: t("공인 IP 1개", "One public IP"), lines: [t("아웃바운드 전용", "Outbound only")], iconName: "public-ip", stroke: INTERNET }));
        exit = [peX + peW, laneY];
      }
    }
    add(arrow([exit, [internetX - 3, exit[1]]], true));

    // ---- Internet. The bottom row is needed only while the deployment host installs or upgrades.
    const { items, release } = internetTargets(wl, t);
    const netW = 268, listTop = topY + 54, itemPitch = Math.min(88, (setupY - 32 - listTop) / Math.max(items.length, 1));
    add(frame(internetX, topY, netW, bottom - topY, {
      title: t("공용 인터넷", "Public internet"), sub: udr ? t("허브 방화벽에서 허용할 주소", "Allow these in the hub firewall") : t("나가는 HTTPS 443", "Outbound HTTPS 443"),
      iconName: "globe", stroke: INTERNET, dash: "6 4",
    }));
    items.forEach((item, i) => add(node(internetX + 12, listTop + i * itemPitch, netW - 24, Math.min(64, itemPitch - 8), { ...item, stroke: SOFT })));
    if (release) {
      const setupMid = setupY + setupH / 2;
      add(`<path d="M${internetX + 12} ${setupY - 26}H${internetX + netW - 12}" stroke="${SOFT}"/>`);
      add(label(internetX + 14, setupY - 9, t("설치 · 업그레이드 때만 (배포 호스트)", "Setup and upgrades only (deploy host)"), { size: 10.5, fill: MUTED, max: netW - 28 }));
      add(node(internetX + 12, setupY, netW - 24, setupH, { title: "Release Hub", lines: [release, t("서명된 릴리스", "Signed releases")], iconName: "box", stroke: SOFT }));
      add(icon("virtual-machine", 62, setupMid - 20, 36));
      add(label(80, setupMid + 34, t("배포 호스트", "Deployment host"), { size: 12, weight: 700, anchor: "middle" }));
      add(label(80, setupMid + 49, t("fdai-hub 실행 VM", "Runs fdai-hub"), { size: 10.5, fill: MUTED, anchor: "middle" }));
      add(arrow([[104, setupMid], [internetX + 9, setupMid]], true));
      add(label((rgX + rgRight) / 2, setupMid - 8, t("설치 · 업그레이드 때만: 서명된 릴리스 확인", "Setup and upgrades only: verify signed releases"), { size: 10.5, fill: INTERNET, anchor: "middle" }));
    }

    // ---- Heading and legend.
    const width = internetX + netW + 16, headY = -10, originY = -40, legendY = bottom + 40, height = legendY + 20 - originY;
    const edition = hubOnly ? "Lifecycle Hub" : (EDITIONS[wl.edition || "lite-observe-alert"] || [wl.edition, wl.edition])[isKo ? 0 : 1];
    const heading = [edition, aks ? "AKS" : "ACA", wl.network_access_mode || "public", wl.region, wl.stage === "post-deploy" ? t("배포 결과", "Deployed") : t("배포 전 계획", "Plan")];
    add(label(16, headY, t("FDAI 배포 아키텍처", "FDAI deployment architecture"), { size: 16, weight: 700 }));
    add(label(width - 16, headY, heading.filter(Boolean).join(" · "), { size: 12, weight: 700, fill: "#334155", anchor: "end" }));
    let legendX = rgX;
    const legend = (sample, value) => {
      add(sample(legendX), label(legendX + 54, legendY + 4, value, { fill: MUTED }));
      legendX += 54 + textWidth(value, 11) + 28;
    };
    legend(x => arrow([[x, legendY], [x + 44, legendY]]), t("사설 경로", "Private path"));
    legend(x => arrow([[x, legendY], [x + 44, legendY]], true), t("공용 인터넷 경로", "Public internet path"));
    if (!hubOnly) legend(x => grant([[x, legendY], [x + 44, legendY]]), t("읽기 역할 부여", "Read roles granted"));
    legend(x => `<rect x="${x + 14}" y="${legendY - 8}" width="26" height="15" rx="3" fill="#fff" stroke="${LINE}" stroke-dasharray="4 3"/>`, t("선택 항목 또는 허브에서 관리", "Optional, or managed in the hub"));
    const marker = (id, color) => `<marker id="fdai-arrow-${id}" viewBox="0 0 10 10" refX="9" refY="5" markerWidth="7" markerHeight="7" orient="auto-start-reverse"><path d="M0 0 10 5 0 10z" fill="${color}"/></marker>`;
    const title = t("왼쪽 운영자에서 오른쪽 공용 인터넷까지의 배포 아키텍처", "Deployment architecture from the operator on the left to the internet on the right");
    return `<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 ${originY} ${width} ${height}" width="${width}" height="${height}" role="img" aria-label="${esc(title)}" font-family="'Malgun Gothic','Apple SD Gothic Neo','Noto Sans KR','Segoe UI',sans-serif">` +
      `<defs>${marker("private", LINE)}${marker("internet", INTERNET)}${marker("grant", GRANT)}</defs><rect y="${originY}" width="${width}" height="${height}" fill="#ffffff"/>${out.join("")}</svg>`;
  }

  // ---- The update of an installation. Same picture as above, but every part comes from Azure: what
  // the update replaces stands out, and everything else is drawn quietly.
  const TONES = {
    change: ["#0f766e", "#e6f6f3"], done: ["#0f766e", "#e6f6f3"], rolling: ["#1d4ed8", "#eff6ff"],
    failed: ["#b42318", "#fef3f2"], warn: ["#b45309", "#fffaeb"], same: [SOFT, "#ffffff"],
  };
  function part(x, y, w, h, { key = "", title, name = "", iconName, version = "", target = "", tag = "", tone = "same", note = "" }) {
    const [stroke, fill] = TONES[tone] || TONES.same, quiet = tone === "same";
    const tagW = tag ? textWidth(tag, 10.5) + 16 : 0;
    const change = target && target !== version;
    const lines = [name, change || version ? "" : note].filter(Boolean);
    const count = 1 + lines.length + (version || change ? 1 : 0);
    let top = y + h / 2 - (count * 16) / 2 + 12;
    const out = [
      `<g data-node="${esc(key)}" data-state="${esc(tone)}">`,
      `<rect x="${x}" y="${y}" width="${w}" height="${h}" rx="8" fill="${fill}" stroke="${stroke}" stroke-width="${quiet ? 1.2 : 2.4}"/>`,
      quiet ? `<g opacity="0.6">${icon(iconName, x + 11, y + h / 2 - 14, 28)}</g>` : icon(iconName, x + 11, y + h / 2 - 14, 28),
      label(x + 49, top, title, { size: 12.5, weight: quiet ? 600 : 700, fill: quiet ? "#475569" : INK, max: w - 63 - tagW }),
    ];
    if (tag) {
      out.push(quiet
        ? label(x + w - 10, top, tag, { size: 10.5, fill: MUTED, anchor: "end" })
        : `<rect x="${x + w - tagW - 8}" y="${top - 13}" width="${tagW}" height="18" rx="9" fill="${stroke}"/>` +
          label(x + w - 8 - tagW / 2, top, tag, { size: 10.5, weight: 700, fill: "#ffffff", anchor: "middle" }));
    }
    for (const line of lines) out.push(label(x + 49, (top += 16), line, { size: 11, fill: MUTED, max: w - 59, middle: true }));
    if (change) {
      out.push(label(x + 49, (top += 17), `${version || "?"} → ${target}`, { size: 12.5, weight: 700, fill: stroke, max: w - 59 }));
    } else if (version) {
      out.push(label(x + 49, (top += 16), version, { size: 11, fill: MUTED }));
    }
    return `${out.join("")}</g>`;
  }

  /** `view` holds the parts that azure-resources.ts read; a part that Azure did not return is left out. */
  // fdai-ignore: fdai.js.inner-html reason=every part comes from label, icon, frame, node, part or arrow, and label escapes
  function updateDiagramSvg(view, { isKo = false } = {}) {
    const t = (ko, en) => (isKo ? ko : en);
    const out = [];
    const add = (...parts) => out.push(...parts);
    const apps = list(view.apps), services = list(view.services), others = list(view.others);
    const internal = view.access === "private";
    const hasPe = services.length > 0;
    const rgX = 150, envX = 188, envW = 300, boxX = envX + 13, boxW = envW - 26, mid = boxX + boxW / 2;
    const peX = 532, peW = 204, svcX = hasPe ? 784 : 532, svcW = 262, rowH = 68, pitch = 86;
    const rgRight = hasPe || others.length ? svcX + svcW + 16 : envX + envW + 42;
    const rgY = 12, vnetY = rgY + 44, subnetY = view.vnet ? vnetY + 44 : rgY, envY = subnetY + 46;
    const rowY = i => envY + 48 + i * pitch, svcY = i => subnetY + 50 + i * pitch;
    const envBottom = rowY(apps.length) + rowH + 14;
    const laneTop = Math.max(envBottom + 24, svcY(services.length + others.length));
    const laneH = 62, laneY = laneTop + laneH / 2, lane = view.route || view.nat;
    const vnetBottom = lane ? laneTop + laneH + 28 : Math.max(envBottom + 28, svcY(services.length + others.length));
    const rgBottom = vnetBottom + 14;
    const keep = view.keep || "";

    add(frame(rgX, rgY, rgRight - rgX, rgBottom - rgY, {
      title: `${t("리소스 그룹", "Resource group")} ${view.group || ""}`, sub: view.region || "", iconName: "resource-groups", stroke: AZURE, dash: "8 4",
    }));
    if (view.vnet) {
      add(frame(rgX + 14, vnetY, (hasPe ? peX + peW + 16 : envX + envW + 26) - rgX - 14, vnetBottom - vnetY, {
        title: `VNet ${view.vnet.name}`, sub: [view.vnet.external ? t("다른 리소스 그룹", "Another resource group") : "", list(view.vnet.cidrs).join(", "), list(view.vnet.peerings).length ? `${t("피어링", "Peering")}: ${view.vnet.peerings.join(", ")}` : ""].filter(Boolean).join(" · "),
        iconName: "virtual-network", stroke: AZURE, dash: "4 3",
      }));
    }
    if (view.appSubnet) add(frame(envX - 12, subnetY, envW + 24, vnetBottom - 14 - subnetY, { title: view.appSubnet.name, sub: view.appSubnet.cidr, iconName: "subnet" }));
    if (hasPe && view.peSubnet) add(frame(peX - 10, subnetY, peW + 20, 42 + services.length * pitch, { title: view.peSubnet.name, sub: view.peSubnet.cidr, iconName: "subnet" }));
    add(frame(envX, envY, envW, envBottom - envY, {
      title: view.aks ? "Azure Kubernetes Service" : t("Azure Container Apps 환경", "Azure Container Apps environment"), sub: view.environment || "",
      iconName: view.aks ? "kubernetes-services" : "container-apps", stroke: SOFT, fill: "#f4f8fc",
    }));

    // ---- Operator and ingress.
    const lbY = rowY(0) + rowH / 2;
    add(icon("users", 50, lbY - 20, 40));
    add(label(70, lbY + 38, t("운영자 브라우저", "Operator browser"), { size: 12, weight: 700, anchor: "middle", max: 132 }));
    if (internal) [t("VPN · Bastion", "VPN or Bastion"), t("또는 피어링된 VNet", "or a peered VNet")].forEach((line, i) => add(label(70, lbY + 54 + i * 14, line, { size: 10.5, fill: MUTED, anchor: "middle", max: 132 })));
    add(arrow([[94, lbY], [boxX - 3, lbY]], view.access === "public"));
    add(label(121, lbY - 7, "HTTPS 443", { size: 10, fill: MUTED, anchor: "middle" }));
    add(part(boxX, rowY(0), boxW, rowH, {
      key: "ingress", iconName: "load-balancer", tag: keep,
      title: internal ? t("내부 Load Balancer", "Internal load balancer") : view.access === "public" ? t("공용 Load Balancer", "Public load balancer") : "Load Balancer",
      name: internal ? t("사설 IP · 공인 IP 없음", "Private IP, no public IP") : "",
    }));
    apps.forEach((app, i) => {
      add(arrow([[mid, rowY(i) + rowH], [mid, rowY(i + 1) - 3]]));
      add(part(boxX, rowY(i + 1), boxW, rowH, app));
    });

    // ---- Private endpoints, what they open, and the services beside the network.
    services.forEach((service, i) => {
      const y = svcY(i), cy = y + rowH / 2;
      add(arrow([[envX + envW, cy], [peX - 3, cy]]));
      add(part(peX, y, peW, rowH, { key: `endpoint/${service.endpoint}`, title: "Private Endpoint", name: service.endpoint, iconName: "private-endpoint", tag: "" }));
      add(arrow([[peX + peW, cy], [svcX - 3, cy]]));
      add(part(svcX, y, svcW, rowH, service));
    });
    others.forEach((service, i) => add(part(svcX, svcY(services.length + i), svcW, rowH, service)));

    // ---- The way out.
    let right = rgRight;
    if (lane) {
      add(part(boxX, laneTop, boxW, laneH, view.route
        ? { key: "route-table", title: t("라우팅 테이블 (UDR)", "Route table (UDR)"), name: view.route.name, note: `0.0.0.0/0 → ${view.route.nextHop}`, iconName: "route-table", tag: keep }
        : { key: "nat", title: "NAT Gateway", name: view.nat.name, iconName: "nat", tag: keep }));
      const farX = rgRight + 34;
      let exit = [boxX + boxW, laneY], internetX = farX;
      if (view.route) {
        const hubW = 218, peer = list(view.vnet?.peerings);
        add(frame(farX, rgY, hubW, rgBottom - rgY, { title: peer.length === 1 ? `${t("허브", "Hub")} ${peer[0]}` : t("허브 VNet", "Hub VNet"), sub: t("이 설치가 관리하지 않음", "Not managed by this installation"), iconName: "virtual-network", stroke: MUTED, dash: "6 4", fill: "#fafafa" }));
        add(arrow([exit, [farX + 9, laneY]]));
        add(part(farX + 12, laneTop, hubW - 24, laneH, { key: "firewall", title: t("방화벽", "Firewall"), name: view.route.nextHop, iconName: "any-firewall" }));
        exit = [farX + hubW - 12, laneY];
        internetX = farX + hubW + 34;
      }
      add(arrow([exit, [internetX + 1, laneY]], true), icon("globe", internetX + 8, laneY - 17, 34));
      add(label(internetX + 25, laneY + 34, t("인터넷", "Internet"), { size: 12, weight: 700, anchor: "middle" }));
      right = internetX + 46;
    }

    // ---- Heading: what is replaced, and what the looks mean.
    const width = right + 16, originY = -44, headY = -14, height = rgBottom + 14 - originY;
    let x = 16;
    for (const entry of list(view.legend)) {
      const [stroke, fill] = TONES[entry.tone] || TONES.same;
      add(`<rect x="${x}" y="${headY - 12}" width="22" height="15" rx="4" fill="${fill}" stroke="${stroke}" stroke-width="${entry.tone === "same" ? 1.2 : 2.4}"/>`);
      add(label(x + 30, headY, entry.text, { size: 13, weight: entry.tone === "same" ? 400 : 700, fill: entry.tone === "same" ? MUTED : stroke }));
      x += 30 + textWidth(entry.text, 13) + 26;
    }
    add(label(width - 16, headY, view.heading || "", { size: 12, weight: 700, fill: "#334155", anchor: "end" }));
    const marker = (id, color) => `<marker id="fdai-arrow-${id}" viewBox="0 0 10 10" refX="9" refY="5" markerWidth="7" markerHeight="7" orient="auto-start-reverse"><path d="M0 0 10 5 0 10z" fill="${color}"/></marker>`;
    return `<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 ${originY} ${width} ${height}" width="${width}" height="${height}" role="img" aria-label="${esc(view.summary)}" font-family="'Malgun Gothic','Apple SD Gothic Neo','Noto Sans KR','Segoe UI',sans-serif">` +
      `<defs>${marker("private", LINE)}${marker("internet", INTERNET)}</defs><rect y="${originY}" width="${width}" height="${height}" fill="#ffffff"/>${out.join("")}</svg>`;
  }

  globalThis.__fdaiNetworkDiagram = Object.freeze({ networkDiagramSvg, updateDiagramSvg, icons: ICONS, ownIcons: OWN_ICONS });
})();
