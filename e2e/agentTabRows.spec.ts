import { test, expect } from "./fixtures";
test("top agent tabs scroll separately above wrapped files", async ({ workbench: page }) => {
  await page.setViewportSize({ width: 910, height: 780 });
  await page.evaluate(async () => {
    const ctrlPath = "/src/editor/core/controller.ts";
    const { useTabs } = await import(/* @vite-ignore */ ctrlPath);
    const { activePane, panes } = useTabs.getState();
    const tabs = Array.from({ length: 20 }, (_, i) => ({
      id: "demo" + i,
      preview: false,
      pinned: false,
      input:
        i % 2
          ? { kind: "agent-session", key: "agent:" + i, data: { task: "demo" + i, title: "Review session " + i } }
          : { kind: "file", key: "/demo/OrderService" + i + ".java", path: "/demo/OrderService" + i + ".java" },
    }));
    useTabs.setState({
      panes: { ...panes, [activePane]: { ...panes[activePane], tabs, active: "demo0", mru: ["demo0"] } },
    });
  });
  const strips = page.getByRole("tablist", { name: "Editor tabs" });
  await expect(strips).toHaveCount(2);
  for (const theme of ["light", "dark"]) {
    await page.evaluate(async (value) => {
      const path = "/src/workbench/theme.ts";
      await (await import(/* @vite-ignore */ path)).setTheme(value);
    }, theme);
    const rows = await strips.evaluateAll((els) =>
      els.map((el) => ({
        lines: new Set([...el.querySelectorAll('[role="tab"]')].map((t) => Math.round(t.getBoundingClientRect().top)))
          .size,
        overflow: el.scrollWidth > el.clientWidth,
        background: getComputedStyle(el.parentElement!).backgroundColor,
      })),
    );
    expect(rows[0]!.lines).toBe(1);
    expect(rows[0]!.overflow).toBe(true);
    expect(rows[1]!.lines).toBeGreaterThan(1);
    expect(rows[0]!.background).not.toBe(rows[1]!.background);
  }
});
