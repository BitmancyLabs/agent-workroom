// Ending a task that changed no file (engine/done.rs): its answer was its work and stays readable, nothing goes into
// the project, and a message opens it again. Workroom offers it and never does it by itself.
import { act, api } from "../lib/api";

export const CLOSED = "Closed. Its answer stays here, and a message opens it again.";
export const closeTask = (id: number) => act(() => api("POST", `/api/tasks/${id}/done`), CLOSED);
export const CLOSE_TITLE = "It changed no file, so there is nothing to bring into your project. Its answer stays readable, and a message opens it again.";
