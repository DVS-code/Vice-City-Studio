import { invoke } from '@tauri-apps/api/core';
import { save } from '@tauri-apps/plugin-dialog';

/** What a 3D view lets one capture: the picture on screen, and its canvas to record. */
export type Capturable = {
  /** The view as it is now, as a PNG. */
  picture: () => Promise<Blob>;
  canvas: HTMLCanvasElement;
};

/** Draws a canvas and hands over its picture; `draw` must run in the same task (the buffer is cleared after it). */
export function pictureOf(canvas: HTMLCanvasElement, draw: () => void): Promise<Blob> {
  draw();
  return new Promise((resolve, reject) => {
    canvas.toBlob((blob) => {
      if (blob) resolve(blob);
      else reject(new Error('the view could not be captured'));
    }, 'image/png');
  });
}

/** Asks where to save a capture; its destination, or null when the user gave up. */
export async function saveCapture(blob: Blob, name: string, extension: 'png' | 'webm'): Promise<string | null> {
  const dest = await save({
    title: 'Save capture',
    defaultPath: `${name.replaceAll(/[<>:"/\\|?*]+/g, '_') || 'capture'}.${extension}`,
    filters: [{ name: extension.toUpperCase(), extensions: [extension] }],
  });
  if (!dest) return null;
  // The bytes go as they are; the path goes in a header, which only takes ASCII.
  await invoke('save_capture', new Uint8Array(await blob.arrayBuffer()), {
    headers: { dest: encodeURIComponent(dest) },
  });
  return dest;
}

/** Records `canvas` until the function returned is called, which answers with the video. */
export function record(canvas: HTMLCanvasElement): () => Promise<Blob> {
  const recorder = new MediaRecorder(canvas.captureStream(60), {
    mimeType: MediaRecorder.isTypeSupported('video/webm;codecs=vp9') ? 'video/webm;codecs=vp9' : 'video/webm',
    videoBitsPerSecond: 16_000_000,
  });
  const chunks: Blob[] = [];
  recorder.addEventListener('dataavailable', (event) => chunks.push(event.data));
  recorder.start();
  return () =>
    new Promise((resolve) => {
      recorder.addEventListener('stop', () => resolve(new Blob(chunks, { type: 'video/webm' })), { once: true });
      recorder.stop();
    });
}
