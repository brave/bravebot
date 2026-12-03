// The code of the extension, for the tests that scan it: each script outside the
// tests, with its comment lines removed.

import { readdirSync, readFileSync } from "node:fs";

const DIRECTORY = new URL("..", import.meta.url);

// The scripts of the extension: file name and its lines of code.
export function scripts() {
  return readdirSync(DIRECTORY)
    .filter((name) => name.endsWith(".js"))
    .map((name) => ({
      name,
      code: readFileSync(new URL(name, DIRECTORY), "utf8")
        .split("\n")
        .filter((line) => !line.trimStart().startsWith("//")),
    }));
}

// The scripts in `found` that can reach `name`, an export of `module`, through an
// import or a re-export. A named import or re-export counts where its braces name
// `name`, under that name or another. A namespace import, an `export *` and a
// dynamic import() of the module reach every export it has, so each counts
// whatever the script then uses, and so does a dynamic import() of something
// other than a string, which could be the module.
export function importersOf(found, name, module) {
  const from = module.replace(/[.*+?^${}()|[\]\\]/g, "\\$&");
  const named = new RegExp(
    `(?:import(?:\\s+[\\w$]+\\s*,)?|export)\\s*\\{([^}]*)\\}\\s*from\\s*["']${from}["']`,
    "g",
  );
  const whole = new RegExp(
    `import\\s+(?:[\\w$]+\\s*,\\s*)?\\*\\s*as\\s+[\\w$]+\\s*from\\s*["']${from}["']` +
      `|export\\s*\\*(?:\\s*as\\s+[\\w$]+)?\\s*from\\s*["']${from}["']` +
      `|\\bimport\\s*\\(\\s*(?:["'\`]${from}["'\`]|[^"'\`\\s])`,
  );
  const word = new RegExp(`\\b${name}\\b`);
  return found
    .filter(({ code }) => {
      const text = code.join("\n");
      return whole.test(text) || [...text.matchAll(named)].some(([, names]) => word.test(names));
    })
    .map((script) => script.name);
}

// How many times `pattern` matches in the code of `scripts`, by file.
export function occurrences(found, pattern) {
  const counts = {};
  for (const { name, code } of found) {
    const count = code.join("\n").match(new RegExp(pattern, "g"))?.length ?? 0;
    if (count > 0) {
      counts[name] = count;
    }
  }
  return counts;
}
