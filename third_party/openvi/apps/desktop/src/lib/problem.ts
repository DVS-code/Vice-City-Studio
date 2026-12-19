/** What a failure most likely comes from, in words that lead somewhere; null when the message says enough. */
export function explain(error: string): string | null {
  const archive = /([\w-]+\.rpf)/i.exec(error)?.[1];
  const missing = /not found|no such file|cannot find|os error [23]\b|introuvable/i.test(error);
  if (missing && archive) {
    return `This needs ${archive}, which is not in the opened folder. Check that the copy is complete and that the folder opened is the one holding the archives.`;
  }
  if (missing) return 'A file this needs is not in the opened folder. Check that the copy is complete.';
  if (/no mesh/i.test(error))
    return 'This resource holds no mesh that can be read yet: nothing is wrong with your copy.';
  if (/permission|access is denied|os error (5|13)\b/i.test(error)) {
    return 'The system refused access to a file. Check its permissions, and that no other program has it locked.';
  }
  if (/no space|os error (28|112)\b/i.test(error)) return 'The disk is full: exports and scans need room in the cache.';
  if (/unexpected end|unexpected eof|failed to fill|corrupt|invalid (zlib|gzip|deflate)/i.test(error)) {
    return 'The data ends early or is damaged: the archive may still be downloading.';
  }
  return null;
}
