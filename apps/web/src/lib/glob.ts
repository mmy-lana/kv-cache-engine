/** Glob matcher for KEYS filtering: `*` any run, `?` single char, `[abc]` class. */
export function globToRegExp(glob: string): RegExp {
  let out = "";
  for (let i = 0; i < glob.length; i++) {
    const c = glob[i];
    if (c === "*") out += "[^/]*";
    else if (c === "?") out += "[^/]";
    else if (c === "[") {
      // copy the class verbatim until ']'
      let j = i + 1;
      let cls = "[";
      if (glob[j] === "!" || glob[j] === "^") {
        cls += "^";
        j++;
      }
      while (j < glob.length && glob[j] !== "]") {
        cls += glob[j].replace(/[-\\^\]]/g, "\\$&");
        j++;
      }
      if (j >= glob.length) {
        // unterminated class → treat '[' literally
        out += "\\[";
      } else {
        out += cls + "]";
        i = j;
      }
    } else out += c.replace(/[.+^${}()|[\]\\]/g, "\\$&");
  }
  return new RegExp(`^${out}$`);
}

export function globMatch(glob: string, candidate: string): boolean {
  try {
    return globToRegExp(glob).test(candidate);
  } catch {
    return false;
  }
}

/** syntactic validation — unbalanced class is the only invalid case we surface */
export function isValidGlob(glob: string): boolean {
  let open = 0;
  for (let i = 0; i < glob.length; i++) {
    if (glob[i] === "[") open++;
    if (glob[i] === "]") open = Math.max(0, open - 1);
  }
  return open === 0;
}
