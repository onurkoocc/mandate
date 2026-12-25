// Every relative link of a page leads to a file, and to a heading where it
// names one.
//
//   node scripts/links.mjs

import { execFileSync } from "node:child_process";
import { existsSync, readFileSync } from "node:fs";
import { dirname, join, normalize } from "node:path";
import { fileURLToPath } from "node:url";

const root = fileURLToPath(new URL("../", import.meta.url));
const pages = execFileSync("git", ["ls-files", "*.md"], { cwd: root, encoding: "utf8" }).split("\n").filter(Boolean);
const text = (page) => readFileSync(join(root, page), "utf8").replace(/^```[\s\S]*?^```/gm, "");
const anchor = (title) => title.toLowerCase().replace(/[^\p{L}\p{N}\s_-]/gu, "").trim().replace(/\s/g, "-");
const anchors = (page) => [...text(page).matchAll(/^#+ (.*)$/gm)].map((found) => anchor(found[1]));

let links = 0;
let problems = 0;
for (const page of pages) {
  for (const [, link] of text(page).matchAll(/\]\(([^)\s]+)\)/g)) {
    if (/^[a-z]+:/.test(link)) continue;
    links += 1;
    const [path, name] = link.split("#");
    const target = path === "" ? page : normalize(join(dirname(page), path)).replaceAll("\\", "/");
    const leads = existsSync(join(root, target)) && (!name || (target.endsWith(".md") && anchors(target).includes(name)));
    if (!leads) {
      console.error(`${page}: ${link} leads nowhere`);
      problems += 1;
    }
  }
}
console.log(`${pages.length} pages, ${links} links, ${problems} problems`);
if (problems > 0) process.exitCode = 1;
