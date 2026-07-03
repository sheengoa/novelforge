import { Component, type ErrorInfo, type ReactNode } from "react";

type PageErrorBoundaryProps = {
  children: ReactNode;
};

type PageErrorBoundaryState = {
  hasError: boolean;
};

export class PageErrorBoundary extends Component<
  PageErrorBoundaryProps,
  PageErrorBoundaryState
> {
  state: PageErrorBoundaryState = {
    hasError: false,
  };

  static getDerivedStateFromError(): PageErrorBoundaryState {
    return { hasError: true };
  }

  componentDidCatch(error: Error, info: ErrorInfo) {
    console.error("NovelForge page crashed", error, info);
  }

  render() {
    if (this.state.hasError) {
      return (
        <section
          role="alert"
          className="mx-auto w-full max-w-3xl rounded-lg border border-blocker/30 bg-blocker/10 p-5 text-sm leading-6 text-blocker sm:p-6"
        >
          <h1 className="text-lg font-semibold">当前页面暂时不可用</h1>
          <p className="mt-2 text-blocker">
            其他工作区仍可继续使用。请切换页面或刷新后重试。
          </p>
        </section>
      );
    }

    return this.props.children;
  }
}
