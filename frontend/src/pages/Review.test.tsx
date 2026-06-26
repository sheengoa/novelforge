import { render, screen } from "@testing-library/react";

import { Review } from "./Review";

describe("Review", () => {
  it("renders fatal evidence and the required action", () => {
    render(<Review />);

    expect(screen.getByRole("heading", { name: "Review arbitration" })).toBeTruthy();
    expect(screen.getByText("Fatal finding evidence")).toBeTruthy();
    expect(screen.getByText("Primary required action")).toBeTruthy();
  });
});
