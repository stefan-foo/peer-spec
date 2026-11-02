# Simplification audit: navigation and content views (2026-11-02)

A read-only audit, done by a Sonnet subagent. Paths are relative to `desktop/src`. The findings are listed with the most
valuable first.

1. **Home.** Delete the subtitle "0 need you · 0 working", the empty line "Nothing needs your attention" and the "Home"
   heading (`features/home/HomeView.tsx:70-77, 91-93`). The title bar and the sidebar badge already show the counts.
2. **Start composer placeholder.** It is helper text ("Tell the agent what you need, e.g. …",
   `features/home/StartComposer.tsx:12-18`). Replace it with a plain placeholder, and drop the tooltip on the project
   selector.
3. **Document bar.** The Read | Source control and the zoom label duplicate the "…" View menu (`app/DocumentBar.tsx:83-98`,
   `app/ViewMenu.tsx:42-72`).
   - Keep them only in the menu and on their shortcuts.
   - Drop the disabled "Zoom" row.
4. **Top-left "…" app menu** (`app/AppMenu.tsx`, `TitleBar.tsx:70, 224`). Every entry already exists elsewhere, so remove
   the menu.
5. **Navigator "Files" view** (`features/projects/ProjectSidebar.tsx:141, 705-715`). Remove it; the document tabs and the
   Documents popover cover the same files.
6. **Navigator header** (`ProjectSidebar.tsx:966-1030`). It has four icons plus a heading menu.
   - Keep "+" visible, and move collapse-all and Sort into the heading menu.
   - Drop the in-sidebar search and its count line (`:1068-1074`), which duplicate Ctrl+K.
7. **Pin buttons** on the navigator and the Discussions panel. Remove them; keep floating automatically when the window is
   narrow.
8. **Specification switcher in the title bar** (`app/SpecificationSwitcher.tsx`). It is a third way to switch
   specifications. Make the breadcrumb a plain label. *Moderate risk.*
9. **Share split button** (`features/collaboration/CollaborationControls.tsx:~205-260`).
   - Make it one icon button that opens one dialog.
   - Helper texts: `ShareDialog.tsx:54, 237-240` and `ShareSections.tsx:89`.
10. **Project page** (`HomeView.tsx:162-186`, `home/SpecificationList.tsx:36-92`). It repeats the sidebar.
    - Keep the name, the composer and a plain list.
    - Remove the column headers, the folder path and the "No specifications" line.
11. **Static captions** to remove:
    - `projects/SpecificationArchiveDialog.tsx:24-27`
    - `projects/NewSpecificationDialog.tsx:176`
    - `review/CreationReviewDialog.tsx:238`
    - `design/VersionHistoryPanel.tsx:179`
    - the bar "Scripts are off until you trust this project" in `design/DesignSurface.tsx:614` and
      `canvas/CanvasSurface.tsx:686` (keep the Trust… button)
    - `SpecificationLocationsDialog.tsx:300`
    - the "Read only" tooltip in `DocumentBar.tsx:74`
12. **Reader placeholder** (`features/reader/ReaderPlaceholder.tsx:43-71`).
    - Delete the dead project branch and the "Select …" lines.
    - An unavailable specification shows only its title and "Locate…".

Also noted: the Discussions panel has three filter pop-ups (Open, All places, Last activity) that are always shown above
"New discussion…". Fold them into one menu.
