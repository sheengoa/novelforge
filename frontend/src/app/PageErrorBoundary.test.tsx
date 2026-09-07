import { fireEvent, render, screen } from "@testing-library/react";
import { afterEach, describe, expect, it, vi } from "vitest";

import { PageErrorBoundary, PanelErrorBoundary } from "./PageErrorBoundary";

function Boom({ resetSignal }: { resetSignal?: number }) {
  // resetSignal 变化时抛错取消，模拟"重试后恢复正常"的外部条件修复。
  if (resetSignal === undefined) {
    throw new Error("面板炸了");
  }
  return <p>面板已恢复</p>;
}

afterEach(() => {
  vi.restoreAllMocks();
});

describe("PageErrorBoundary", () => {
  it("catches a crashing subtree and retries by remounting it", () => {
    const consoleError = vi
      .spyOn(console, "error")
      .mockImplementation(() => undefined);

    const { rerender } = render(
      <PageErrorBoundary>
        <Boom />
      </PageErrorBoundary>,
    );

    expect(screen.getByRole("alert").textContent).toContain(
      "当前页面暂时不可用",
    );
    expect(screen.queryByText("面板已恢复")).toBeNull();

    // 修复外部条件后点击"重试"：子树以新 key 重挂并恢复渲染。
    rerender(
      <PageErrorBoundary>
        <Boom resetSignal={1} />
      </PageErrorBoundary>,
    );
    fireEvent.click(screen.getByTestId("error-boundary-retry"));

    expect(screen.getByText("面板已恢复")).toBeTruthy();
    expect(screen.queryByRole("alert")).toBeNull();
    expect(consoleError).toHaveBeenCalled();
  });

  it("keeps working after repeated crash-retry cycles", () => {
    vi.spyOn(console, "error").mockImplementation(() => undefined);

    function AlwaysBoom(): React.JSX.Element {
      throw new Error("持续崩溃");
    }

    const { rerender } = render(
      <PageErrorBoundary>
        <AlwaysBoom />
      </PageErrorBoundary>,
    );
    expect(screen.getByRole("alert")).toBeTruthy();

    fireEvent.click(screen.getByTestId("error-boundary-retry"));
    // 子组件仍然抛错：边界再次兜住，不向外传播。
    expect(screen.getByRole("alert")).toBeTruthy();

    rerender(
      <PageErrorBoundary>
        <Boom resetSignal={1} />
      </PageErrorBoundary>,
    );
    fireEvent.click(screen.getByTestId("error-boundary-retry"));
    expect(screen.getByText("面板已恢复")).toBeTruthy();
  });
});

describe("PanelErrorBoundary", () => {
  it("degrades only the wrapped panel and shows the panel-level copy", () => {
    vi.spyOn(console, "error").mockImplementation(() => undefined);

    render(
      <div>
        <p>页面其他区域</p>
        <PanelErrorBoundary>
          <Boom />
        </PanelErrorBoundary>
      </div>,
    );

    expect(screen.getByText("页面其他区域")).toBeTruthy();
    expect(screen.getByRole("alert").textContent).toContain(
      "该面板暂时不可用",
    );
    expect(screen.getByRole("alert").textContent).toContain("重试");

    // 重试后仅该面板恢复。
    fireEvent.click(screen.getByTestId("error-boundary-retry"));
    // Boom 未收到 resetSignal 仍抛错，但边界兜住且其他区域不受影响。
    expect(screen.getByText("页面其他区域")).toBeTruthy();
    expect(screen.getByRole("alert")).toBeTruthy();
  });

  it("recovers the panel when the underlying cause is fixed", () => {
    vi.spyOn(console, "error").mockImplementation(() => undefined);

    const { rerender } = render(
      <PanelErrorBoundary>
        <Boom />
      </PanelErrorBoundary>,
    );
    expect(screen.getByRole("alert")).toBeTruthy();

    rerender(
      <PanelErrorBoundary>
        <Boom resetSignal={1} />
      </PanelErrorBoundary>,
    );
    fireEvent.click(screen.getByTestId("error-boundary-retry"));

    expect(screen.getByText("面板已恢复")).toBeTruthy();
    expect(screen.queryByRole("alert")).toBeNull();
  });
});
