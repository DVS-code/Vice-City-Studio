import { useState } from 'react';

import { type Outcome, runExport } from '../lib/actions';
import { formatSeconds } from '../lib/audio';
import { formatOffset, formatSize } from '../lib/format';
import type { Entry } from '../lib/fs';
import { movieInfo, saveMovie } from '../lib/movies';
import { SavedNote } from './copy';
import { PanelButton, PENDING, PreviewSection, Properties, useSettled } from './preview';

/** What a Bink video's header says; its frames are not decoded. */
export function MoviePreview({ root, entry }: { root: string; entry: Entry }) {
  const info = useSettled(entry.path, () => movieInfo(root, entry.path), 150);
  const [saved, setSaved] = useState<Outcome | null>(null);
  const movie = info.state === 'ready' ? info.value : null;
  function later(value: string | number | false | null): string | number | null | typeof PENDING {
    if (movie) return value === false ? null : value;
    return info.state === 'failed' ? null : PENDING;
  }

  return (
    <PreviewSection>
      <Properties
        rows={[
          ['Offset', entry.offset === undefined ? null : formatOffset(entry.offset), true],
          ['Size', formatSize(entry.size), true],
          ['Format', later(movie && (movie.signature.startsWith('KB2') ? 'Bink 2' : 'Bink')) ?? null],
          ['Resolution', later(movie && `${movie.width}×${movie.height}`), true],
          ['Length', later(movie && formatSeconds(movie.seconds)), true],
          ['Frames', later(movie && movie.frames), true],
          ['Frame rate', later(movie && `${movie.fps.toFixed(2)} fps`), true],
          ['Key frames', later(movie && movie.keyframes), true],
          [
            'Sound',
            later(
              movie &&
                (movie.audio
                  .map((track) => `${(track.sampleRate / 1000).toFixed(1)} kHz ${track.stereo ? 'stereo' : 'mono'}`)
                  .join(', ') ||
                  'none'),
            ),
          ],
        ]}
      />
      {movie && !movie.intact && (
        <p className="mt-2 text-warning">Its table of frames is cut short: the file may be incomplete.</p>
      )}
      {info.state === 'failed' && <p className="mt-2 text-destructive select-text">{info.error}</p>}
      <p className="mt-2 text-muted-foreground">
        OpenVI does not play Bink videos; saved, one plays in a player that reads them.
      </p>
      <div className="mt-2">
        <PanelButton
          label="Save video…"
          onClick={() => runExport(() => saveMovie(root, entry.path, entry.name), setSaved)}
        />
      </div>
      <SavedNote outcome={saved} className="mt-2 text-muted-foreground" />
    </PreviewSection>
  );
}
