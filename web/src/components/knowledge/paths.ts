/** Folder choices from a flat file list, including ancestors. */
export function foldersFromFiles(files: { path: string }[]): string[] {
  const paths = new Set<string>();
  for (const file of files) {
    const parts = file.path.split("/");
    parts.pop();
    for (let i = 1; i <= parts.length; i++) {
      paths.add(parts.slice(0, i).join("/"));
    }
  }
  return [...paths].sort();
}
