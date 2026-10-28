import { threadApi } from "./threads";
import { messageApi } from "./messages";
import { usageApi } from "./usage";
import { preferencesApi } from "./preferences";
import { taskApi } from "./tasks";
import { fileApi } from "./files";
import { chatApi } from "./chat";
import { adminApi } from "./admin";
import { audioApi } from "./audio";
import { workspaceApi } from "./workspace";
import { memoryApi } from "./memory";
import { artifactsApi } from "./artifacts";
import { runsApi } from "./runs";
import { agentsApi } from "./agents";
import { groupsApi } from "./groups";
import { observeApi } from "./observe";
import { notesApi } from "./notes";
import { schedulesApi } from "./schedules";

export const api = {
  ...threadApi,
  ...messageApi,
  ...taskApi,
  ...fileApi,
  ...chatApi,
  ...adminApi,
  ...audioApi,
  ...workspaceApi,
  ...memoryApi,
  ...usageApi,
  ...preferencesApi,
  ...artifactsApi,
  ...runsApi,
  ...agentsApi,
  ...groupsApi,
  ...observeApi,
  ...notesApi,
  ...schedulesApi,
};

export type { ChatStreamRequest } from "./_client";
