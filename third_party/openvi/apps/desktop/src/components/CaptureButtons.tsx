import { Camera, CircleStop, Video } from 'lucide-react';
import { useEffect, useRef, useState } from 'react';

import { type Outcome, runExport } from '../lib/actions';
import { type Capturable, record, saveCapture } from '../lib/capture';

/** A picture of a 3D view, or a video of it until stopped. */
export function CaptureButtons({
  view,
  name,
  onDone,
}: {
  view: () => Capturable | null;
  name: string;
  onDone: (outcome: Outcome) => void;
}) {
  const [recording, setRecording] = useState(false);
  const stop = useRef<(() => Promise<Blob>) | null>(null);
  // A view that goes while it is recorded drops the video.
  useEffect(
    () => () => {
      void stop.current?.();
    },
    [],
  );

  function picture() {
    const current = view();
    if (current) runExport(async () => saveCapture(await current.picture(), name, 'png'), onDone);
  }

  function toggle() {
    if (stop.current) {
      const finish = stop.current;
      stop.current = null;
      setRecording(false);
      runExport(async () => saveCapture(await finish(), name, 'webm'), onDone);
      return;
    }
    const current = view();
    if (!current) return;
    try {
      stop.current = record(current.canvas);
      setRecording(true);
    } catch (error) {
      onDone({ error: `Recording is not available here: ${String(error)}` });
    }
  }

  return (
    <>
      <button
        type="button"
        title="Save a picture of the view"
        aria-label="Save a picture of the view"
        onClick={picture}
        className="grid size-6 place-items-center rounded-sm text-foreground hover:bg-muted"
      >
        <Camera className="size-3.5" />
      </button>
      <button
        type="button"
        aria-pressed={recording}
        title={recording ? 'Stop recording and save the video' : 'Record a video of the view'}
        aria-label={recording ? 'Stop recording' : 'Record a video of the view'}
        onClick={toggle}
        className={`grid size-6 place-items-center rounded-sm hover:bg-muted ${recording ? 'text-destructive' : 'text-foreground'}`}
      >
        {recording ? <CircleStop className="size-3.5" /> : <Video className="size-3.5" />}
      </button>
    </>
  );
}
