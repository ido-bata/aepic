import { afterEach, expect, test } from "bun:test";
import { isUnsavedProject, sessionBegin, sessionEnd } from "../../crates/aepic-cli/template/scripts/ae";

const discard = Symbol("discard");

function host(result: unknown = true) {
  const calls: unknown[] = [];
  const project = {
    file: null as object | null,
    numItems: 0,
    close(option: unknown) {
      calls.push(option);
      return result;
    },
  };
  const app = {
    project: project as typeof project | null,
    newProject(): void {
      throw new Error("unexpected replacement");
    },
  };
  Object.assign(globalThis, { app, CloseOptions: { DO_NOT_SAVE_CHANGES: discard } });
  return { app, project, calls };
}

afterEach(() => {
  Reflect.deleteProperty(globalThis, "app");
  Reflect.deleteProperty(globalThis, "CloseOptions");
});

test("admit an empty untitled project and propagate successful close", () => {
  const { calls } = host();
  expect(sessionBegin()).toBe(true);
  expect(isUnsavedProject()).toBe(true);
  expect(sessionEnd()).toBe(true);
  expect(calls).toEqual([discard]);
});

test("saving the empty fixture blocks both admission and discard", () => {
  const { project, calls } = host();
  expect(sessionBegin()).toBe(true);
  project.file = { name: "untitled" };
  expect(isUnsavedProject()).toBe(false);
  expect(sessionBegin).toThrow("unsafe e2e session");
  expect(sessionEnd()).toBe(false);
  expect(calls).toEqual([]);
});

test("a populated project is not replaced or admitted", () => {
  const { project, calls } = host();
  project.numItems = 1;
  expect(sessionBegin).toThrow("unsafe e2e session");
  expect(calls).toEqual([]);
});

test("project creation must leave a verifiable empty unsaved project", () => {
  const { app, project, calls } = host();
  app.project = null;
  expect(sessionEnd()).toBe(false);
  app.newProject = () => {};
  expect(sessionBegin).toThrow("unsafe e2e session");
  app.newProject = () => { app.project = project; };
  project.numItems = 1;
  expect(sessionBegin).toThrow("unsafe e2e session");
  app.project = null;
  project.numItems = 0;
  expect(sessionBegin()).toBe(true);
  expect(calls).toEqual([]);
});

for (const result of [false, null, 1, "true"]) {
  test(`close result ${JSON.stringify(result)} does not confirm disposal`, () => {
    const { calls } = host(result);
    expect(sessionEnd()).toBe(false);
    expect(calls).toEqual([discard]);
  });
}
