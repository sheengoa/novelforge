import { fireEvent, render, screen } from "@testing-library/react";
import { afterEach, describe, expect, it, vi } from "vitest";

import { RevisionDiffPanel, type RevisionDiffHunk } from "./RevisionDiffPanel";

const hunks: RevisionDiffHunk[] = [
  {
    id: "hunk-1",
    before: "林越低声说，自己还有退路。",
    after: "林越低声说，自己已经没有退路。",
  },
  {
    id: "hunk-2",
    before: "山风吹过。",
    after: "山风卷着血腥气吹过。",
  },
];

describe("RevisionDiffPanel", () => {
  afterEach(() => {
    vi.restoreAllMocks();
  });

  it("renders VSCode-style removed and added segments", () => {
    render(<RevisionDiffPanel hunks={hunks} onAccept={() => undefined} onRevert={() => undefined} />);

    expect(screen.getByText("返修 Diff")).toBeTruthy();
    expect(screen.getByText((_, element) => element?.textContent === "- 林越低声说，自己还有退路。").className).toContain("bg-red-500/15");
    expect(screen.getByText((_, element) => element?.textContent === "+ 林越低声说，自己已经没有退路。").className).toContain(
      "bg-green-500/15",
    );
  });

  it("marks inline character-level removals and additions inside a hunk", () => {
    render(<RevisionDiffPanel hunks={hunks} onAccept={() => undefined} onRevert={() => undefined} />);

    expect(screen.getByText("还有").className).toContain("line-through");
    expect(screen.getByText("已经没有").className).toContain("bg-green-500/25");
  });

  it("lets users accept or revert each hunk", () => {
    const onAccept = vi.fn();
    const onRevert = vi.fn();

    render(<RevisionDiffPanel hunks={hunks} onAccept={onAccept} onRevert={onRevert} />);

    fireEvent.click(screen.getAllByRole("button", { name: "确认此段" })[0]);
    fireEvent.click(screen.getAllByRole("button", { name: "回退此段" })[1]);

    expect(onAccept).toHaveBeenCalledWith("hunk-1");
    expect(onRevert).toHaveBeenCalledWith("hunk-2");
  });

  it("lets users edit a candidate hunk before accepting it", () => {
    const onAccept = vi.fn();

    render(<RevisionDiffPanel hunks={hunks} onAccept={onAccept} onRevert={() => undefined} />);

    fireEvent.change(screen.getByLabelText("编辑 hunk-1 候选文本"), {
      target: { value: "林越低声说，自己真的已经没有退路。" },
    });
    fireEvent.click(screen.getAllByRole("button", { name: "确认此段" })[0]);

    expect(onAccept).toHaveBeenCalledWith("hunk-1", "林越低声说，自己真的已经没有退路。");
  });

  it("lets users keep both original and rewritten text for a hunk", () => {
    const onAccept = vi.fn();

    render(<RevisionDiffPanel hunks={hunks} onAccept={onAccept} onRevert={() => undefined} />);

    fireEvent.change(screen.getByLabelText("编辑 hunk-1 候选文本"), {
      target: { value: "林越低声说，自己绝无退路。" },
    });
    fireEvent.click(screen.getAllByRole("button", { name: "保留两者" })[0]);

    expect(onAccept).toHaveBeenCalledWith(
      "hunk-1",
      "林越低声说，自己还有退路。\n林越低声说，自己绝无退路。",
    );
    expect(screen.getByLabelText("合并结果预览").textContent).toContain(
      "林越低声说，自己还有退路。\n林越低声说，自己绝无退路。",
    );
  });

  it("tracks hunk decisions and supports batch accept or revert", () => {
    const onAccept = vi.fn();
    const onRevert = vi.fn();

    render(<RevisionDiffPanel hunks={hunks} onAccept={onAccept} onRevert={onRevert} />);

    fireEvent.click(screen.getAllByRole("button", { name: "确认此段" })[0]);
    expect(screen.getByText("已确认")).toBeTruthy();
    expect(screen.getAllByRole("button", { name: "确认此段" })[0].hasAttribute("disabled")).toBe(
      true,
    );

    fireEvent.click(screen.getByRole("button", { name: "全部回退" }));
    expect(onRevert).toHaveBeenCalledWith("hunk-2");
    expect(screen.getByText("已回退")).toBeTruthy();

    fireEvent.click(screen.getByRole("button", { name: "全部确认" }));
    expect(onAccept).toHaveBeenCalledWith("hunk-1");
    expect(onAccept).toHaveBeenCalledWith("hunk-2");
  });

  it("filters hunks by merge decision status", () => {
    const onAccept = vi.fn();

    render(<RevisionDiffPanel hunks={hunks} onAccept={onAccept} onRevert={() => undefined} />);

    fireEvent.click(screen.getAllByRole("button", { name: "确认此段" })[0]);
    fireEvent.click(screen.getByRole("button", { name: "仅待处理" }));

    expect(screen.queryByTestId("revision-hunk-hunk-1")).toBeNull();
    expect(screen.getByTestId("revision-hunk-hunk-2")).toBeTruthy();
    expect(screen.getByText("1 / 1")).toBeTruthy();

    fireEvent.click(screen.getByRole("button", { name: "仅已确认" }));

    expect(screen.getByTestId("revision-hunk-hunk-1")).toBeTruthy();
    expect(screen.queryByTestId("revision-hunk-hunk-2")).toBeNull();
  });

  it("keeps the active hunk in range when realtime hunks shrink", () => {
    const onAccept = vi.fn();
    const onRevert = vi.fn();

    const { rerender } = render(
      <RevisionDiffPanel hunks={hunks} onAccept={onAccept} onRevert={onRevert} />,
    );

    fireEvent.click(screen.getByRole("button", { name: "下一处" }));
    rerender(<RevisionDiffPanel hunks={[hunks[0]]} onAccept={onAccept} onRevert={onRevert} />);

    expect(screen.getByText("1 / 1")).toBeTruthy();
    expect(screen.getByTestId("revision-hunk-hunk-1").getAttribute("aria-current")).toBe("true");

    fireEvent.keyDown(screen.getByLabelText("返修 Diff 面板"), { ctrlKey: true, key: "Backspace" });

    expect(onRevert).toHaveBeenCalledWith("hunk-1");
  });

  it("navigates between revision hunks", () => {
    render(<RevisionDiffPanel hunks={hunks} onAccept={() => undefined} onRevert={() => undefined} />);

    expect(screen.getByText("1 / 2")).toBeTruthy();
    expect(screen.getByTestId("revision-hunk-hunk-1").getAttribute("aria-current")).toBe("true");

    fireEvent.click(screen.getByRole("button", { name: "下一处" }));
    expect(screen.getByText("2 / 2")).toBeTruthy();
    expect(screen.getByTestId("revision-hunk-hunk-2").getAttribute("aria-current")).toBe("true");

    fireEvent.click(screen.getByRole("button", { name: "上一处" }));
    expect(screen.getByTestId("revision-hunk-hunk-1").getAttribute("aria-current")).toBe("true");
  });

  it("scrolls the active hunk into view while navigating", () => {
    const scrollIntoView = vi.fn();
    Element.prototype.scrollIntoView = scrollIntoView;

    render(<RevisionDiffPanel hunks={hunks} onAccept={() => undefined} onRevert={() => undefined} />);

    scrollIntoView.mockClear();
    fireEvent.click(screen.getByRole("button", { name: "下一处" }));

    expect(scrollIntoView).toHaveBeenLastCalledWith({
      block: "nearest",
      behavior: "smooth",
    });
  });


  it("navigates revision hunks with Alt arrow shortcuts", () => {
    render(<RevisionDiffPanel hunks={hunks} onAccept={() => undefined} onRevert={() => undefined} />);

    const panel = screen.getByLabelText("返修 Diff 面板");
    fireEvent.keyDown(panel, { altKey: true, key: "ArrowDown" });

    expect(screen.getByText("2 / 2")).toBeTruthy();
    expect(screen.getByTestId("revision-hunk-hunk-2").getAttribute("aria-current")).toBe("true");

    fireEvent.keyDown(panel, { altKey: true, key: "ArrowUp" });

    expect(screen.getByText("1 / 2")).toBeTruthy();
    expect(screen.getByTestId("revision-hunk-hunk-1").getAttribute("aria-current")).toBe("true");
  });

  it("accepts or reverts the active hunk with merge-editor keyboard actions", () => {
    const onAccept = vi.fn();
    const onRevert = vi.fn();

    render(<RevisionDiffPanel hunks={hunks} onAccept={onAccept} onRevert={onRevert} />);

    const panel = screen.getByLabelText("返修 Diff 面板");
    fireEvent.keyDown(panel, { ctrlKey: true, key: "Enter" });
    expect(onAccept).toHaveBeenCalledWith("hunk-1");

    fireEvent.click(screen.getByRole("button", { name: "下一处" }));
    fireEvent.keyDown(panel, { ctrlKey: true, key: "Backspace" });
    expect(onRevert).toHaveBeenCalledWith("hunk-2");
  });

  it("does not apply merge-editor keyboard actions while editing candidate text", () => {
    const onAccept = vi.fn();
    const onRevert = vi.fn();

    render(<RevisionDiffPanel hunks={hunks} onAccept={onAccept} onRevert={onRevert} />);

    const editor = screen.getByLabelText("编辑 hunk-1 候选文本");
    fireEvent.keyDown(editor, { ctrlKey: true, key: "Enter" });
    fireEvent.keyDown(editor, { ctrlKey: true, key: "Backspace" });

    expect(onAccept).not.toHaveBeenCalled();
    expect(onRevert).not.toHaveBeenCalled();
  });

  it("switches to a side-by-side merge view", () => {
    render(<RevisionDiffPanel hunks={hunks} onAccept={() => undefined} onRevert={() => undefined} />);

    fireEvent.click(screen.getByRole("button", { name: "并排视图" }));

    expect(screen.getAllByText("原文").length).toBe(2);
    expect(screen.getAllByText("改写").length).toBe(2);
    expect(screen.getByText("林越低声说，自己还有退路。")).toBeTruthy();
    expect(screen.getAllByText("林越低声说，自己已经没有退路。").length).toBeGreaterThan(0);
  });

  it("shows a merged preview that follows hunk decisions", () => {
    render(<RevisionDiffPanel hunks={hunks} onAccept={() => undefined} onRevert={() => undefined} />);

    expect(screen.getByLabelText("合并结果预览").textContent).toContain("林越低声说，自己还有退路。");
    expect(screen.getByLabelText("合并结果预览").textContent).toContain("山风吹过。");

    fireEvent.change(screen.getByLabelText("编辑 hunk-1 候选文本"), {
      target: { value: "林越低声说，自己绝无退路。" },
    });
    fireEvent.click(screen.getAllByRole("button", { name: "确认此段" })[0]);

    expect(screen.getByLabelText("合并结果预览").textContent).toContain("林越低声说，自己绝无退路。");
    expect(screen.getByLabelText("合并结果预览").textContent).not.toContain("林越低声说，自己还有退路。");

    fireEvent.click(screen.getAllByRole("button", { name: "回退此段" })[1]);

    expect(screen.getByLabelText("合并结果预览").textContent).toContain("山风吹过。");
    expect(screen.getByLabelText("合并结果预览").textContent).not.toContain("山风卷着血腥气吹过。");
  });

  it("shows an empty state when there are no revision changes", () => {
    render(<RevisionDiffPanel hunks={[]} onAccept={() => undefined} onRevert={() => undefined} />);

    expect(screen.getByText("暂无返修差异")).toBeTruthy();
  });
});
