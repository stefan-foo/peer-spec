import { type ReactNode, useId } from "react";

/**
 * A titled list of Home or a project page: a heading with the number of rows, then the rows.
 * A section that has a state to say (a failed read) passes it as `notice`; the caller draws no
 * section at all when there is nothing to list, so a calm page stays calm.
 */
export function HomeSection({
  title,
  count,
  notice,
  bare = false,
  children,
}: {
  title: string;
  /** The number of rows, drawn beside the title; omitted where the count adds nothing. */
  count?: number;
  notice?: ReactNode;
  /** The children are the section's own content (a table), not the rows of a list. */
  bare?: boolean;
  children: ReactNode;
}) {
  const titleId = useId();
  return (
    <section className="home-section" aria-labelledby={titleId}>
      <h2 id={titleId} className="home-section-title">
        {title}
        {count !== undefined && <span className="home-section-count">{count}</span>}
      </h2>
      {notice}
      {bare ? children : <ul className="home-rows">{children}</ul>}
    </section>
  );
}
