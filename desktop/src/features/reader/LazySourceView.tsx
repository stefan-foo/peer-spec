import { type ComponentProps, lazy, Suspense } from "react";

const SourceView = lazy(() => import("./SourceView").then((module) => ({ default: module.SourceView })));

/**
 * {@link SourceView} loaded on first use, so the editor library is not parsed before a person opens
 * a source view. Until it has loaded, an empty view of the same box and background stands in, so
 * nothing shifts when the editor appears.
 */
export function LazySourceView(props: ComponentProps<typeof SourceView>) {
  return (
    <Suspense fallback={<div className="source-view" role="region" aria-label="Source" />}>
      <SourceView {...props} />
    </Suspense>
  );
}
