// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

import { expect, test, type FrameLocator, type Locator } from "@playwright/test";
import { expectSettingsHierarchy } from "./settings-hierarchy";
import { openSurface, revealSettingsSection, routeMocks } from "./settings-mock-page";

const settings = [
  ["settings.html", "General settings"],
  ["settings-models.html", "Models"],
  ["settings-runtime.html", "Runtime policies"],
  ["settings-memory.html", "Operator memory"],
  ["settings-iam.html", "Identity and access"],
  ["settings-integrations.html", "Integrations"],
  ["settings-diagnostics.html", "Diagnostics"],
] as const;
const specimens = ["settings-preferences", "settings-catalog", "settings-policy", "settings-access", "settings-diagnostics"];

async function expectGeometry(region: Locator) {
  expect(await region.evaluate((element) => ({
    document: document.documentElement.scrollWidth <= innerWidth,
    region: element.scrollWidth <= element.clientWidth,
    children: [...element.querySelectorAll(".cs-setting-row, .cs-settings-card, .cs-settings-option-card, .cp-form, .cp-table-wrap")]
      .filter((child) => child.getBoundingClientRect().width > 0)
      .every((child) => child.scrollWidth <= child.clientWidth + 1),
  }))).toEqual({ document: true, region: true, children: true });
}

async function controlMeasurements(region: Locator) {
  return region.locator(".cs-control-button:visible, .cs-control-input:visible, .cs-control-select:visible, .cs-control-segmented > button:visible, .cp-tab:visible, .cs-control-switch:visible").evaluateAll((controls) =>
    controls.map((control) => ({
      label: control.getAttribute("aria-label") || control.textContent?.trim().replace(/\s+/g, " ") || control.getAttribute("placeholder") || control.tagName,
      height: control.getBoundingClientRect().height,
      clipped: control.scrollHeight > control.clientHeight + 1 || control.scrollWidth > control.clientWidth + 1,
    })),
  );
}

async function expectControlHeights(region: Locator, height = 34) {
  const controls = await controlMeasurements(region);
  expect(controls.filter((control) => control.height < height || control.clipped)).toEqual([]);
}

async function expectBriefingGeometry(region: Locator, height = 34) {
  const geometry = await region.evaluate((element) => {
    const input = element.querySelector("input")!;
    const controls = [input, element.querySelector(":scope > span")!, element.querySelector("button")!];
    const rects = controls.map((control) => control.getBoundingClientRect());
    return {
      inputWidth: input.getBoundingClientRect().width,
      heights: rects.map((rect) => rect.height),
      centers: rects.map((rect) => rect.top + rect.height / 2),
      viewportWidth: innerWidth,
    };
  });
  expect(geometry.inputWidth).toBe(64);
  expect(geometry.heights).toEqual([height, height, height]);
  expect(Math.max(...geometry.centers) - Math.min(...geometry.centers))
    .toBeLessThanOrEqual(geometry.viewportWidth <= 640 ? height + 8 : 1);
}

async function exerciseAccessTabs(frame: FrameLocator) {
  for (const label of ["Users", "Role definitions", "Access requests", "My access"]) {
    const tab = frame.getByRole("tab", { name: label, exact: true });
    await tab.click();
    await expect(tab).toHaveAttribute("aria-selected", "true");
    await expect(frame.getByRole("tabpanel")).toHaveCount(1);
    await expectGeometry(frame.getByRole("tabpanel"));
  }
}

async function exerciseLanguagePicker(picker: Locator) {
  const english = picker.getByRole("button", { name: "English", exact: true });
  const korean = picker.getByRole("button", { name: "Korean", exact: true });
  const width = await picker.evaluate((element) => element.getBoundingClientRect().width);
  expect(width).toBeLessThanOrEqual(320);
  await expect(english).toHaveAttribute("aria-pressed", "true");
  await expect(english).toHaveCSS("background-color", "rgb(37, 99, 235)");
  await expect(english).toHaveCSS("color", "rgb(255, 255, 255)");
  await expect(english).toHaveCSS("font-weight", "600");
  const selectedColors = await english.evaluate((element) => ({
    text: getComputedStyle(element).color,
    background: getComputedStyle(element).backgroundColor,
  }));
  expect(contrast(selectedColors.text, selectedColors.background)).toBeGreaterThanOrEqual(4.5);
  await korean.click();
  await expect(korean).toHaveAttribute("aria-pressed", "true");
  await expect(korean).toHaveCSS("background-color", "rgb(37, 99, 235)");
  await expect(english).toHaveCSS("font-weight", "400");
  await expect(picker.locator('[aria-pressed="true"]')).toHaveCount(1);
  expect(await picker.evaluate((element) => element.getBoundingClientRect().width)).toBe(width);
  await english.focus();
  await english.press("Space");
  await expect(english).toHaveAttribute("aria-pressed", "true");
  await expect(english).toHaveCSS("outline-color", "rgb(37, 99, 235)");
  await expectGeometry(picker);
}

function contrast(first: string, second: string) {
  function luminance(color: string) {
    const channels = color.match(/^rgb\((\d+), (\d+), (\d+)\)$/);
    if (!channels) throw new Error(`Expected an opaque RGB color, received ${color}`);
    const linear = (channel: number) => {
      const value = channel / 255;
      return value <= 0.04045 ? value / 12.92 : ((value + 0.055) / 1.055) ** 2.4;
    };
    return 0.2126 * linear(Number(channels[1])) + 0.7152 * linear(Number(channels[2])) + 0.0722 * linear(Number(channels[3]));
  }
  const values = [luminance(first), luminance(second)];
  return (Math.max(...values) + 0.05) / (Math.min(...values) + 0.05);
}

async function expectSettingsReadability(region: Locator) {
  const title = region.locator(".cs-settings-section-head :is(h2,h3), .cp-section-head h2").first();
  await expect(title).toHaveCSS("font-size", "20px");
  await expectSettingsHierarchy(region);
  const description = region.locator(".cs-settings-section-head p, .cs-setting-row small, .cp-header p, .cs-readonly-banner").first();
  await expect(description).toHaveCSS("font-size", "14px");
  const colors = await description.evaluate((element) => {
    let surface: Element | null = element;
    let background = "rgba(0, 0, 0, 0)";
    while (surface && background === "rgba(0, 0, 0, 0)") {
      background = getComputedStyle(surface).backgroundColor;
      surface = surface.parentElement;
    }
    return { text: getComputedStyle(element).color, background };
  });
  expect(contrast(colors.text, colors.background)).toBeGreaterThanOrEqual(7);
  const boundaries = await region.locator(".cs-control-segmented, .cs-control-input:not(:disabled), .cs-control-select:not(:disabled)").evaluateAll((controls) =>
    controls.map((control) => {
      const style = getComputedStyle(control);
      const outlined = style.borderTopStyle === "none";
      return {
        border: outlined ? style.outlineColor : style.borderTopColor,
        edgeWidth: parseFloat(outlined ? style.outlineWidth : style.borderTopWidth),
        background: style.backgroundColor,
      };
    }),
  );
  for (const boundary of boundaries) {
    expect(boundary.edgeWidth).toBeGreaterThanOrEqual(1);
    expect(contrast(boundary.border, boundary.background)).toBeGreaterThanOrEqual(3);
  }
}

test.describe("Clear neutral Settings mocks", () => {
  test.describe.configure({ mode: "serial" });
  test.beforeEach(async ({ page }, testInfo) => {
    test.skip(testInfo.project.name !== "desktop-chromium", "Desktop acceptance precedes responsive validation.");
    await page.setViewportSize({ width: 1440, height: 900 });
    await page.emulateMedia({ reducedMotion: "reduce" });
    await routeMocks(page);
  });

  test("Models buttons, selects and compact actions have the same measured height", async ({ page }, testInfo) => {
    const frame = await openSurface(page, "settings-models.html");
    await revealSettingsSection(frame, ".cs-domain-editor");
    const presentation = await frame.locator("body").evaluate((body) => {
      const sheet = [...document.styleSheets].find((item) => item.href?.includes("/settings-neutral.css"));
      return {
        width: innerWidth,
        coarse: matchMedia("(pointer: coarse)").matches,
        controlHeight: getComputedStyle(body).getPropertyValue("--cs-control-height"),
        sectionTitleSize: getComputedStyle(body).getPropertyValue("--cs-type-section-title-size"),
        stylesheet: sheet?.href,
      };
    });
    await testInfo.attach("models-presentation.json", {
      body: JSON.stringify(presentation, null, 2),
      contentType: "application/json",
    });
    expect(presentation).toMatchObject({ coarse: false, controlHeight: "34px", sectionTitleSize: "20px" });
    const controls = await controlMeasurements(frame.locator("main"));
    await testInfo.attach("models-control-heights.json", {
      body: JSON.stringify(controls, null, 2),
      contentType: "application/json",
    });
    await frame.locator(".cs-domain-editor").scrollIntoViewIfNeeded();
    await page.screenshot({ path: testInfo.outputPath("models-control-heights-desktop.png") });
    expect(controls.length).toBeGreaterThan(10);
    await expectControlHeights(frame.locator("main"));
  });

  test("desktop routes share the palette without changing evidence or native controls", async ({ page }, testInfo) => {
    const errors: string[] = [];
    page.on("pageerror", (error) => errors.push(error.message));
    for (const [file, title] of settings) {
      const frame = await openSurface(page, file);
      await expect(frame.getByRole("heading", { level: 1 })).toContainText(title);
      await expect(frame.locator("body")).toHaveCSS("color", "rgb(38, 38, 38)");
      await expect(frame.locator("body")).toHaveCSS("background-color", "rgb(255, 255, 255)");
      expect(await frame.locator("body").evaluate((element) =>
        getComputedStyle(element).getPropertyValue("--cs-steel").trim(),
      )).toBe("#2563eb");
      await expectGeometry(frame.locator("main"));
      await expectControlHeights(frame.locator("main"));
      await expectSettingsReadability(frame.locator("main"));
      if (file === "settings.html") {
        const language = frame.getByRole("group", { name: "Language", exact: true });
        await exerciseLanguagePicker(language);
        await language.screenshot({ path: testInfo.outputPath("language-picker-desktop.png") });
        const dimensions = [];
        for (const label of ["Theme", "Language", "Answer detail", "Answer format", "Timezone"]) {
          const control = await revealSettingsSection(frame, `[aria-label="${label}"]`);
          dimensions.push(await control.evaluate((element) => ({ width: element.getBoundingClientRect().width, height: element.getBoundingClientRect().height })));
        }
        expect(dimensions).toEqual(Array.from({ length: 5 }, () => ({ width: 320, height: 34 })));
        await revealSettingsSection(frame, ".cs-settings-briefing-create");
        const briefing = frame.locator(".cs-settings-briefing-create");
        await expectBriefingGeometry(briefing);
        await briefing.screenshot({ path: testInfo.outputPath("briefing-compact-desktop.png") });
        for (const [name, choice] of [["Theme", "Dark"], ["Answer detail", "Deep"], ["Answer format", "Chart"]] as const) {
          await revealSettingsSection(frame, `[aria-label="${name}"]`);
          const group = frame.getByRole("group", { name, exact: true });
          const selected = group.getByRole("button", { name: choice, exact: true });
          await selected.click();
          await expect(selected).toHaveAttribute("aria-pressed", "true");
          await expect(selected).toHaveCSS("background-color", "rgb(37, 99, 235)");
          await expect(group.locator('[aria-pressed="true"]')).toHaveCount(1);
        }
        await expect(frame.locator("body")).toHaveAttribute("data-chat-theme", "clear-neutral");
        for (const [name, choice] of [["Theme", "Light"], ["Answer detail", "Standard"], ["Answer format", "Prose"]] as const) {
          await revealSettingsSection(frame, `[aria-label="${name}"]`);
          await frame.getByRole("group", { name, exact: true }).getByRole("button", { name: choice, exact: true }).click();
        }
        await revealSettingsSection(frame, "#settings-appearance");
        const toggle = frame.locator('input[type="checkbox"]').nth(1);
        await expect(toggle).toBeChecked();
        await toggle.focus();
        await page.keyboard.press("Space");
        await expect(toggle).not.toBeChecked();
        await page.keyboard.press("Space");
        await expect(toggle.locator("+ span")).toHaveCSS("background-color", "rgb(37, 99, 235)");
        await expect(toggle.locator("+ span")).toHaveCSS("outline-width", "2px");
        expect(await toggle.locator("+ span").evaluate((element) =>
          parseFloat(getComputedStyle(element, "::after").transitionDuration),
        )).toBeLessThan(0.001);
        await revealSettingsSection(frame, "#settings-context");
        await expect(frame.getByRole("button", { name: "Save user context" })).toBeDisabled();
        await frame.locator('[aria-labelledby="settings-context"]').screenshot({ path: testInfo.outputPath("user-context-desktop.png") });
      }
      if (file === "settings-models.html") {
        await revealSettingsSection(frame, "#models-operator-preferences");
        await expect(frame.locator(".cs-settings-option-card")).toHaveCount(3);
        const primary = frame.getByRole("button", { name: "Save narrator preference" });
        await expect(primary).toHaveCSS("background-color", "rgb(37, 99, 235)");
        await primary.hover();
        await expect(primary).toHaveCSS("color", "rgb(255, 255, 255)");
        await revealSettingsSection(frame, "#models-catalog");
        await expect(frame.getByRole("button", { name: "Unavailable", exact: true })).toBeDisabled();
        await frame.locator("#models-catalog").scrollIntoViewIfNeeded();
        await page.screenshot({ path: testInfo.outputPath("models-catalog-desktop.png") });
      }
      if (file === "settings-runtime.html") {
        await expect(frame.getByText("Unavailable", { exact: true }).last()).toHaveCSS("color", "rgb(102, 102, 102)");
        await expect(frame.getByText("Restart required", { exact: true }).last()).toHaveCSS("color", "rgb(180, 83, 9)");
        await revealSettingsSection(frame, "[data-cp-form]");
        const field = frame.getByRole("textbox", { name: "Override value" });
        await field.fill("12 min");
        await expect(field).toHaveCSS("outline-color", "rgb(37, 99, 235)");
        await frame.getByRole("button", { name: "Save revisioned override" }).click();
        await expect(field).toHaveValue("12 min");
        await expect(frame.locator(".cs-readonly-banner")).toContainText("does not save");
      }
      if (file === "settings-iam.html") await exerciseAccessTabs(frame);
      if (file === "settings-diagnostics.html") {
        await expect(frame.getByText("Unknown", { exact: true })).toHaveCSS("color", "rgb(102, 102, 102)");
        await expect(frame.getByText("operator@example.com", { exact: true })).toBeVisible();
      }
      await frame.getByRole("tab").first().click();
      await frame.locator("body").evaluate(() => scrollTo(0, 0));
      await page.screenshot({ path: testInfo.outputPath(`${file}-desktop.png`) });
    }
    expect(errors).toEqual([]);
  });

  test("desktop gallery registers all Settings patterns and preserves palette isolation", async ({ page }, testInfo) => {
    const errors: string[] = [];
    page.on("pageerror", (error) => errors.push(error.message));
    for (const id of specimens) {
      const frame = await openSurface(page, `components.html::${id}`);
      const specimen = frame.locator(`#${id}`);
      await expect(specimen).toHaveAttribute("data-gallery-status", "Documented");
      await expect(frame.locator('[data-gallery-status="Review required"]')).toHaveCount(0);
      await expect(specimen.locator(".cs-settings-specimen")).toHaveCSS("color", "rgb(38, 38, 38)");
      await expectGeometry(specimen);
      await expectControlHeights(specimen.locator(".cs-settings-specimen"));
      await expect(frame.getByRole("navigation", { name: "Component subviews" }).locator('[aria-current="page"]')).toHaveAttribute("href", `#view=patterns:${id}`);
      if (id === "settings-preferences") {
        await expectBriefingGeometry(specimen.locator(".cs-settings-briefing-create"));
        await expectSettingsReadability(specimen);
        await exerciseLanguagePicker(specimen.getByRole("group", { name: "Sample language" }));
        const detail = specimen.getByRole("group", { name: "Sample answer detail" });
        await detail.getByRole("button", { name: "Deep" }).click();
        await expect(detail.getByRole("button", { name: "Deep" })).toHaveAttribute("aria-pressed", "true");
        await expect(detail.locator('[aria-pressed="true"]')).toHaveCount(1);
        const format = specimen.getByRole("group", { name: "Sample answer format" });
        await format.getByRole("button", { name: "Chart" }).click();
        await expect(format.getByRole("button", { name: "Chart" })).toHaveCSS("background-color", "rgb(37, 99, 235)");
      }
      if (id === "settings-access") {
        await exerciseAccessTabs(frame);
        await specimen.getByRole("tab", { name: "My access" }).focus();
        await page.keyboard.press("End");
        await expect(specimen.getByRole("tab", { name: "Access requests" })).toBeFocused();
        await expect(specimen.getByRole("tab", { name: "Access requests" })).toHaveAttribute("aria-selected", "true");
      }
      if (id === "settings-diagnostics") {
        await expect(specimen.getByText("Failed", { exact: true })).toHaveCSS("color", "rgb(198, 40, 40)");
        await expect(specimen.getByRole("status")).toHaveAttribute("aria-busy", "true");
      }
      const effectiveBackground = () => specimen.locator(".cs-settings-specimen").evaluate((element) => {
        let surface: Element | null = element;
        let background = "rgba(0, 0, 0, 0)";
        while (surface && background === "rgba(0, 0, 0, 0)") {
          background = getComputedStyle(surface).backgroundColor;
          surface = surface.parentElement;
        }
        return background;
      });
      const background = await effectiveBackground();
      await frame.getByRole("button", { name: "Dark preview", exact: true }).click();
      await expect.poll(() => specimen.locator(".cs-settings-specimen").evaluate(
        (element) => getComputedStyle(element).backgroundColor,
      )).toBe("rgb(29, 32, 35)");
      const darkState = await specimen.locator(".cs-settings-specimen").evaluate((element) => ({
        text: getComputedStyle(element).color,
        directBackground: getComputedStyle(element).backgroundColor,
        theme: document.body.getAttribute("data-theme"),
        matchesDarkRule: element.matches('.cs-components-page[data-theme="dark"] .cs-settings-specimen'),
      }));
      expect(
        contrast(darkState.text, darkState.directBackground),
        `${id}: ${JSON.stringify(darkState)}`,
      )
        .toBeGreaterThanOrEqual(4.5);
      await frame.getByRole("button", { name: "Light preview", exact: true }).click();
      await expect.poll(effectiveBackground).toBe(background);
      await specimen.scrollIntoViewIfNeeded();
      await page.screenshot({ path: testInfo.outputPath(`${id}-desktop.png`) });
    }
    const frame = page.frameLocator("iframe");
    await frame.getByRole("searchbox", { name: "Find a component" }).fill("settings");
    for (const id of specimens) {
      await expect(frame.locator(`[data-gallery-subindex] a[href="#view=patterns:${id}"]`)).toBeVisible();
    }
    expect(errors).toEqual([]);
  });

  test("touch devices retain comfortable controls even in a wide viewport", async ({ browser }, testInfo) => {
    const context = await browser.newContext({ hasTouch: true, viewport: { width: 1280, height: 900 } });
    try {
      const page = await context.newPage();
      await routeMocks(page);
      for (const [file] of settings) {
        const frame = await openSurface(page, file);
        expect(await frame.locator("body").evaluate(() => matchMedia("(pointer: coarse)").matches)).toBe(true);
        await expectControlHeights(frame.locator("main"), 44);
        await expectGeometry(frame.locator("main"));
        if (file === "settings.html") {
          await revealSettingsSection(frame, ".cs-settings-briefing-create");
          const briefing = frame.locator(".cs-settings-briefing-create");
          await expectBriefingGeometry(briefing, 44);
          await briefing.screenshot({ path: testInfo.outputPath("briefing-wide-touch.png") });
        }
      }
      for (const id of specimens) {
        const frame = await openSurface(page, `components.html::${id}`);
        await expectControlHeights(frame.locator(`#${id} .cs-settings-specimen`), 44);
      }
    } finally {
      await context.close();
    }
  });

  test("accepted Settings and gallery layouts remain usable in constrained and mobile shells", async ({ page }, testInfo) => {
    for (const viewport of [{ width: 993, height: 641 }, { width: 840, height: 760 }, { width: 390, height: 844 }]) {
      await page.setViewportSize(viewport);
      const controlHeight = viewport.width === 390 ? 44 : 34;
      for (const [file] of settings) {
        const frame = await openSurface(page, file, true);
        await expectGeometry(frame.locator("main"));
        await expectSettingsHierarchy(frame.locator("main"));
        if (file === "settings.html") {
          const language = frame.getByRole("group", { name: "Language", exact: true });
          await exerciseLanguagePicker(language);
          await language.screenshot({ path: testInfo.outputPath(`language-picker-${viewport.width}.png`) });
          const themeWidth = await frame.getByRole("group", { name: "Theme", exact: true }).evaluate((element) => element.getBoundingClientRect().width);
          expect(await language.evaluate((element) => element.getBoundingClientRect().width)).toBe(themeWidth);
          await revealSettingsSection(frame, ".cs-settings-briefing-create");
          const briefing = frame.locator(".cs-settings-briefing-create");
          await expectBriefingGeometry(briefing, controlHeight);
          await briefing.screenshot({ path: testInfo.outputPath(`briefing-${viewport.width}.png`) });
        }
        if (file === "settings-iam.html") await exerciseAccessTabs(frame);
        const description = frame.locator(".cs-setting-row small:visible, .cs-settings-card small:visible").first();
        if (await description.count()) {
          await description.evaluate((element) => {
            element.textContent = "확인되지 않은 긴 운영 대상 / " + "long-unbroken-identifier".repeat(8) + " / 2026-09-06T02:00:00Z";
          });
        }
        const identifier = frame.locator("td code:visible").first();
        if (await identifier.count()) {
          await identifier.evaluate((element) => {
            element.textContent = "example-long-identifier".repeat(8);
          });
        }
        await expectGeometry(frame.locator("main"));
        await expectControlHeights(frame.locator("main"), controlHeight);
        await frame.locator("body").evaluate(() => scrollTo(0, 0));
        await page.screenshot({ path: testInfo.outputPath(`${file}-${viewport.width}.png`) });
      }
      for (const id of specimens) {
        const frame = await openSurface(page, `components.html::${id}`, true);
        const specimen = frame.locator(`#${id}`);
        await expectGeometry(specimen);
        await expectControlHeights(specimen.locator(".cs-settings-specimen"), controlHeight);
        if (id === "settings-preferences") {
          await expectSettingsHierarchy(specimen);
          await expectBriefingGeometry(specimen.locator(".cs-settings-briefing-create"), controlHeight);
          await exerciseLanguagePicker(specimen.getByRole("group", { name: "Sample language" }));
        }
        if (id === "settings-access") await exerciseAccessTabs(frame);
        await specimen.scrollIntoViewIfNeeded();
        await page.screenshot({ path: testInfo.outputPath(`${id}-${viewport.width}.png`) });
      }
    }
    await page.setViewportSize({ width: 1440, height: 900 });
    const frame = await openSurface(page, "settings.html");
    await expectGeometry(frame.locator("main"));
  });
});
