// The team chats, of every organization (GET /api/rooms); lib/here.ts says which the open one holds.
import { useQuery } from "@tanstack/react-query";
import { api } from "./api";
import { queryClient } from "./query";

export type RoomRow = { id: number; name: string; org: string; busy: boolean; last_ts: number; project: { id: number; name: string } | null; agents: { id: string; name: string }[] };
type Rooms = { rooms: RoomRow[] };

export const useRooms = () => useQuery<Rooms>({ queryKey: ["rooms"], queryFn: () => api("GET", "/api/rooms") });
export const roomsNow = () => queryClient.getQueryData<Rooms>(["rooms"])?.rooms;
