/**
 * A non-routed gallery of every base control, laid out like the native workbench window and its
 * agent activity panel, for visual comparison with the Swift app (desktop/DESIGN.md). It is
 * reachable in development at /src/components/gallery.html and is not part of the production build.
 */
import { type ReactElement, useState } from "react";

import { appearanceOptions } from "../theme/appearance";
import { useAppearance } from "../theme/useAppearance";

import {
  Button,
  IconButton,
  InfoButton,
  InlineNotice,
  ListRow,
  PopUpButton,
  SegmentedControl,
  SelectableList,
  Separator,
  SplitView,
  Toolbar,
  ToolbarGroup,
  ToolbarSpacer,
  ToolbarTitle,
} from "./index";
import { Icon } from "./icons/Icon";

import "./Gallery.css";

interface Request {
  id: string;
  state: string;
  position: string;
  instruction: string;
  caption: string;
}

const requests: ReadonlyArray<Request> = [
  {
    id: "a",
    state: "Queued",
    position: "Queue position 2",
    instruction: "Update cancellation and ordering rules after source review",
    caption: "Chat 5a0b9a50 · fixture",
  },
  {
    id: "b",
    state: "Queued",
    position: "Queue position 1",
    instruction: "Suggest exact changes",
    caption: "Chat ff8f9039 · fixture",
  },
  {
    id: "c",
    state: "Completed",
    position: "",
    instruction: "Rewrite the retry section",
    caption: "Chat 1c2d3e4f · fixture",
  },
];

const specifications = [
  { id: "readme", title: "README.md", detail: "spec" },
  { id: "design", title: "design.md", detail: "spec/design.md" },
  { id: "tasks", title: "tasks.md", detail: "spec/tasks.md" },
];

const editingModes = [
  { value: "single", label: "Single worker" },
  { value: "parallel", label: "Parallel sessions" },
  { value: "sequential", label: "Sequential sessions" },
] as const;

const readerModes = [
  { value: "read", label: "Read" },
  { value: "source", label: "Source" },
] as const;

/** Shows every base control in the workbench layout. */
export function Gallery(): ReactElement {
  const { preference: appearance, setPreference: setAppearance } = useAppearance();
  const [mode, setMode] = useState<(typeof editingModes)[number]["value"]>("single");
  const [reader, setReader] = useState<(typeof readerModes)[number]["value"]>("read");
  const [selectedRequest, setSelectedRequest] = useState<string | undefined>("b");
  const [selectedDocument, setSelectedDocument] = useState<string | undefined>("readme");
  const [noticeVisible, setNoticeVisible] = useState(true);
  const request = requests.find((candidate) => candidate.id === selectedRequest);

  return (
    <div className="gallery">
      <Toolbar label="Gallery toolbar">
        <ToolbarTitle>Peer Spec</ToolbarTitle>
        <Separator orientation="vertical" />
        <ToolbarTitle>spec › README.md</ToolbarTitle>
        <ToolbarSpacer />
        <ToolbarGroup>
          <SegmentedControl label="Presentation" segments={readerModes} value={reader} onChange={setReader} />
          <PopUpButton
            label="Appearance"
            options={appearanceOptions}
            value={appearance}
            onChange={setAppearance}
          />
          <IconButton label="Hide outline" icon={<Icon name="outline" />} variant="borderless" />
        </ToolbarGroup>
      </Toolbar>

      {noticeVisible ? (
        <div className="gallery-notice">
          <InlineNotice
            title="Couldn’t open specification"
            onDismiss={() => {
              setNoticeVisible(false);
            }}
          >
            Path no longer exists: No such file or directory (os error 2)
          </InlineNotice>
        </div>
      ) : null}

      <div className="gallery-body">
        <SplitView
          orientation="horizontal"
          panes={[
            {
              id: "sidebar",
              label: "Projects sidebar",
              defaultSize: 310,
              minSize: 250,
              maxSize: 440,
              content: (
                <div className="gallery-sidebar">
                  <div className="gallery-sidebar-header">
                    <span>Projects</span>
                    <IconButton
                      label="Close notice"
                      icon={<Icon name="close" size={12} />}
                      variant="borderless"
                      size="small"
                    />
                  </div>
                  <SelectableList
                    label="Specifications"
                    items={specifications}
                    getId={(item) => item.id}
                    selectedId={selectedDocument}
                    onSelect={setSelectedDocument}
                    renderItem={(item) => <ListRow title={item.title} subtitle={item.detail} />}
                  />
                </div>
              ),
            },
            {
              id: "reader",
              label: "Reader",
              minSize: 360,
              content: (
                <div className="gallery-reader">
                  <h1>Cancellation rules</h1>
                  <p>
                    Body text is 13 px in the system font. Secondary text is quieter, and links use the accent
                    color.
                  </p>
                  <p className="gallery-secondary">Secondary caption · reading position is preserved.</p>
                  <div className="gallery-row">
                    <Button>Open in browser</Button>
                    <Button variant="prominent">Add project…</Button>
                    <Button size="small">Resume</Button>
                    <Button disabled>Disabled</Button>
                  </div>
                  <InlineNotice severity="warning" title="The queue stopped dispatching work">
                    Resume the queue to continue.
                  </InlineNotice>
                  <InlineNotice severity="information">
                    Your earlier data folder was kept. Delete it when you no longer need it.
                  </InlineNotice>
                </div>
              ),
            },
            {
              id: "inspector",
              label: "Inspector",
              defaultSize: 420,
              minSize: 340,
              maxSize: 600,
              content: (
                <div className="gallery-inspector">
                  <div className="gallery-inspector-header">
                    <div>
                      <div className="gallery-title">Activity</div>
                      <div className="gallery-caption">A single worker runs submitted requests</div>
                    </div>
                    <div className="gallery-row">
                      <PopUpButton
                        label="Editing mode"
                        options={editingModes}
                        value={mode}
                        onChange={setMode}
                      />
                      <InfoButton
                        title="About editing mode"
                        details="A single worker runs submitted requests one at a time, in the order they were queued."
                      />
                    </div>
                  </div>
                  <Separator />
                  <div className="gallery-requests">
                    <SplitView
                      orientation="horizontal"
                      panes={[
                        {
                          id: "requests",
                          label: "Request list",
                          defaultSize: 150,
                          minSize: 120,
                          maxSize: 260,
                          content: (
                            <SelectableList
                              label="Requests"
                              items={requests}
                              getId={(item) => item.id}
                              selectedId={selectedRequest}
                              onSelect={setSelectedRequest}
                              renderItem={(item) => (
                                <ListRow
                                  overline={item.state}
                                  trailing={item.position}
                                  title={item.instruction}
                                  subtitle={item.caption}
                                />
                              )}
                            />
                          ),
                        },
                        {
                          id: "detail",
                          label: "Request detail",
                          minSize: 160,
                          content: (
                            <div className="gallery-detail">
                              <div className="gallery-title">{request?.state ?? "Select a request"}</div>
                              <p>{request?.instruction}</p>
                              <div className="gallery-row">
                                <Button>Edit queued request</Button>
                                <Button>Remove</Button>
                              </div>
                            </div>
                          ),
                        },
                      ]}
                    />
                  </div>
                </div>
              ),
            },
          ]}
        />
      </div>
    </div>
  );
}
