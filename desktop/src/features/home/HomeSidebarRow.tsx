import { Icon } from "../../components";
import { useHome } from "./HomeState";
import { countLabel } from "./homeModel";

/**
 * The sidebar's first row, above the Projects header: Home, selected while the window shows Home
 * (no specification selected), with the number of discussions waiting for the person. Choosing it
 * clears the specification selection, which shows Home. It is a button in the sidebar's tab
 * order, outside the project tree.
 */
export function HomeSidebarRow({ selected, onSelect }: { selected: boolean; onSelect: () => void }) {
  const { waiting } = useHome();
  const count = waiting.count;
  return (
    <button
      type="button"
      className="sidebar-home-row"
      data-selected={selected}
      aria-current={selected ? "page" : undefined}
      aria-label={count === 0 ? "Home" : `Home, ${String(count)} waiting for you`}
      onClick={onSelect}
    >
      <span className="sidebar-home-icon">
        <Icon name="home" size={14} />
      </span>
      <span className="sidebar-home-label">Home</span>
      {count > 0 && (
        <span className="sidebar-home-count" title="Waiting for you" aria-hidden="true">
          {countLabel(count)}
        </span>
      )}
    </button>
  );
}
