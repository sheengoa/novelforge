import { fireEvent, render, screen } from "@testing-library/react";
import { describe, expect, it, vi } from "vitest";

import { RevisionDiffPanel, type RevisionDiffHunk } from "./RevisionDiffPanel";

const hunks: RevisionDiffHunk[] = [
  {
    id: "hunk-1",
    instruction: "修正连续性",
    before: "林越低声说，自己还有退路。",
    after: "林越低声说，自己已经没有退路。",
  },
  {
    id: "hunk-2",
    instruction: "增强现场感",
    before: "山风吹过。",
    after: "山风卷着血腥气吹过。",
  },
];

describe("RevisionDiffPanel", () => {
  it("renders the frozen Before/After review surface", () => {
    render(<RevisionDiffPanel hunks={hunks} />);

    expect(screen.getByTestId("revision-diff-panel")).toBeTruthy();
    expect(screen.getByText("修订审查")).toBeTruthy();
    expect(screen.getAllByText("Before")).toHaveLength(2);
    expect(screen.getAllByText("After")).toHaveLength(2);
    expect(screen.getByText("林越低声说，自己还有退路。")).toBeTruthy();
    expect(screen.getByText("林越低声说，自己已经没有退路。")).toBeTruthy();
    expect(screen.getByText("已加载 2/2 · 2 pending")).toBeTruthy();
  });

  it("routes apply and reject actions to the corresponding callbacks", () => {
    const onAccept = vi.fn();
    const onRevert = vi.fn();

    render(<RevisionDiffPanel hunks={hunks} onAccept={onAccept} onRevert={onRevert} />);

    fireEvent.click(screen.getAllByRole("button", { name: "应用到正文" })[0]);

    expect(onAccept).toHaveBeenCalledWith("hunk-1");
    expect(screen.getByText("已应用")).toBeTruthy();

    const secondRender = render(<RevisionDiffPanel hunks={hunks} onRevert={onRevert} />);
    const rejectButtons = secondRender.getAllByRole("button", { name: "拒绝" });
    fireEvent.click(rejectButtons[rejectButtons.length - 1]);
    expect(onRevert).toHaveBeenCalledWith("hunk-2");
    expect(screen.getByText("已拒绝")).toBeTruthy();
  });

  it("supports the baseline async decision callback", () => {
    const onDecision = vi.fn().mockResolvedValue(undefined);

    render(<RevisionDiffPanel hunks={[hunks[0]]} onDecision={onDecision} />);

    fireEvent.click(screen.getByRole("button", { name: "应用到正文" }));

    expect(onDecision).toHaveBeenCalledWith("hunk-1", "apply");
    expect(screen.getByText("已应用")).toBeTruthy();
  });

  it("shows a pending action and disables all hunk actions while a request is in flight", () => {
    render(<RevisionDiffPanel hunks={hunks} pendingHunkId="hunk-1" />);

    expect(screen.getByRole("button", { name: "正在应用..." })).toHaveProperty("disabled", true);
    expect(screen.getAllByRole("button", { name: "拒绝" })[0]).toHaveProperty("disabled", true);
    expect(screen.getByRole("button", { name: "应用到正文" })).toHaveProperty("disabled", true);
  });

  it("keeps server action state and pending counts in sync with loaded totals", () => {
    render(
      <RevisionDiffPanel
        hunks={[
          { ...hunks[0], action: "accepted" },
          { ...hunks[1], action: "reverted" },
        ]}
        loaded={2}
        total={4}
        onLoadMore={() => undefined}
      />,
    );

    expect(screen.getByText("已加载 2/4 · 0 pending")).toBeTruthy();
    expect(screen.getByText("已应用")).toBeTruthy();
    expect(screen.getByText("已拒绝")).toBeTruthy();
    expect(screen.getByRole("button", { name: "加载更多修订" })).toBeTruthy();
  });

  it("loads more revision hunks and disables the control while loading", () => {
    const onLoadMore = vi.fn();
    const { rerender } = render(
      <RevisionDiffPanel hunks={[hunks[0]]} loaded={1} total={2} onLoadMore={onLoadMore} />,
    );

    fireEvent.click(screen.getByRole("button", { name: "加载更多修订" }));
    expect(onLoadMore).toHaveBeenCalledTimes(1);

    rerender(
      <RevisionDiffPanel
        hunks={[hunks[0]]}
        loaded={1}
        total={2}
        isLoading
        onLoadMore={onLoadMore}
      />,
    );
    expect(screen.getByRole("button", { name: "加载中" })).toHaveProperty("disabled", true);
  });

  it("renders the frozen empty state", () => {
    render(<RevisionDiffPanel hunks={[]} />);

    expect(screen.getByText("选中正文片段后，可在这里审查返修差异。")).toBeTruthy();
    expect(screen.queryByText("暂无返修差异")).toBeNull();
  });
});
