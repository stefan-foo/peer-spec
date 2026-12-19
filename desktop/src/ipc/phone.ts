import type { PhoneAccessStatus } from "../generated/bindings";
import { call } from "./host";

export const phoneStatus = (): Promise<PhoneAccessStatus> => call("phone_status");
export const startPhoneAccess = (address: string | null, phoneAddress: string | null, remember = false): Promise<void> =>
  call("start_phone_access", { address, phone_address: phoneAddress, remember });
export const stopPhoneAccess = (): Promise<void> => call("stop_phone_access");
export const invitePhone = (): Promise<string> => call("invite_phone");
export const openPhonePairing = (): Promise<void> => call("open_phone_pairing");
export const approvePhone = (pin: string, attemptId: string | null): Promise<void> =>
  call("approve_phone", { pin, attempt_id: attemptId });
export const declinePhone = (pin: string, attemptId: string | null): Promise<void> =>
  call("decline_phone", { pin, attempt_id: attemptId });
export const revokePhone = (pin: string): Promise<void> => call("revoke_phone", { pin });
