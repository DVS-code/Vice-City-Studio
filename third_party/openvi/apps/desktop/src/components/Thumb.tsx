import { Box } from 'lucide-react';
import { useEffect, useRef, useState } from 'react';

/** A small picture of a model, drawn once it comes into view. */
export function Thumb({ root, path, className = '' }: { root: string; path: string; className?: string }) {
  const host = useRef<HTMLSpanElement>(null);
  const [url, setUrl] = useState<string | null>(null);
  const [failed, setFailed] = useState(false);

  useEffect(() => {
    const element = host.current;
    if (!element) return;
    let current = true;
    setUrl(null);
    setFailed(false);
    const observer = new IntersectionObserver((entries) => {
      if (!entries.some((entry) => entry.isIntersecting)) return;
      observer.disconnect();
      void import('../lib/thumbs')
        .then(({ thumbnail }) => (current ? thumbnail(root, path) : null))
        .then(
          (value) => current && setUrl(value),
          () => current && setFailed(true),
        );
    });
    observer.observe(element);
    return () => {
      current = false;
      observer.disconnect();
    };
  }, [root, path]);

  return (
    <span
      ref={host}
      className={`grid shrink-0 place-items-center overflow-hidden rounded-sm bg-background ${className}`}
    >
      {url ? (
        <img src={url} alt="" className="h-full w-full object-contain" />
      ) : (
        <Box className={`size-4 ${failed ? 'text-input' : 'animate-pulse text-muted-foreground'}`} />
      )}
    </span>
  );
}
