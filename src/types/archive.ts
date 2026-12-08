import type { ThemeId } from "../utils/themes";

export interface SerializedError {
  code: string;
  message: string;
  vk_code?: number | null;
  captcha_sid?: string | null;
  captcha_img?: string | null;
}

export interface TokenCapabilitiesDto {
  canReadMessages: boolean;
  messagesDiagnostic: string | null;
}

export interface AuthStatusDto {
  authenticated: boolean;
  userId: number | null;
  fullName: string | null;
  screenName: string | null;
  photoUrl: string | null;
  persistedInKeychain: boolean;
  tokenFingerprint: string | null;
  capabilities: TokenCapabilitiesDto;
}

export interface AppSettings {
  archiveRoot: string;
  downloadWorkers: number;
  maxFileSizeMb: number;
  theme: ThemeId;
  rememberToken: boolean;
  enabledMediaTypes: string[];
  convertHeicToJpg: boolean;
  keepOriginalHeic: boolean;
  autoCheckUpdates: boolean;
}

export interface UpdateInfoDto {
  currentVersion: string;
  latestVersion: string;
  updateAvailable: boolean;
  releaseUrl: string;
  releaseNotes: string;
  publishedAt: string | null;
  installKind: "setup" | "portable" | "dmg" | "appimage" | "deb" | string;
  assetName: string | null;
  assetUrl: string | null;
  sha256sumsUrl: string | null;
}

export interface DownloadedUpdateDto {
  filePath: string;
  fileName: string;
  sha256: string;
  verified: boolean;
  installKind: "setup" | "portable" | "dmg" | "appimage" | "deb" | string;
}

export interface AuthBridgeSessionDto {
  port: number;
  nonce: string;
  expiresInSec: number;
}

export interface VkConversationSummary {
  peerId: number;
  peerType: string;
  title: string;
  photoUrl: string | null;
  lastMessageId: number | null;
  lastMessageDate: number | null;
  lastMessagePreview: string | null;
}

export interface ConversationsPage {
  count: number;
  items: VkConversationSummary[];
}

export interface PeerRecord {
  peerId: number;
  peerType: string;
  title: string;
  photoUrl: string | null;
  lastSyncedAt: number | null;
  messageCount: number;
  updatedAt: number;
}

export interface AttachmentDto {
  id: number;
  messageId: number;
  peerId: number;
  attType: string;
  vkOwnerId: number | null;
  vkMediaId: number | null;
  date: number | null;
  title: string | null;
  ext: string | null;
  mimeType: string | null;
  localPath: string | null;
  previewLocalPath: string | null;
  sha256: string | null;
  sizeBytes: number | null;
  width: number | null;
  height: number | null;
  durationSec: number | null;
  waveformJson: string | null;
  transcript: string | null;
  transcriptState: string | null;
  metadataJson: string | null;
  downloadStatus: string;
  errorMessage: string | null;
}

export interface MessageDto {
  id: number;
  peerId: number;
  vkMessageId: number;
  cmid: number | null;
  fromId: number;
  senderName: string;
  date: number;
  body: string;
  replyToVkId: number | null;
  fwdJson: string | null;
  isOutgoing: boolean;
  source: string;
  attachments: AttachmentDto[];
}

export interface SearchHitDto {
  messageId: number;
  peerId: number;
  peerTitle: string;
  vkMessageId: number;
  fromId: number;
  senderName: string;
  date: number;
  sourceKind: "message" | "transcript" | string;
  snippet: string;
  body: string;
}

export interface VoiceMessageItemDto {
  attachmentId: number;
  messageId: number;
  peerId: number;
  peerTitle: string;
  fromId: number;
  senderName: string;
  date: number;
  durationSec: number | null;
  waveformJson: string | null;
  transcript: string | null;
  transcriptState: string | null;
  localPath: string | null;
  downloadStatus: string;
}

export interface TimelinePoint {
  month: string;
  count: number;
}

export interface HeatmapCell {
  weekday: number;
  hour: number;
  count: number;
}

export interface ParticipantStat {
  fromId: number;
  name: string;
  messageCount: number;
  voiceCount: number;
  attachmentCount: number;
}

export interface AttachmentBreakdown {
  attType: string;
  count: number;
  downloadedCount: number;
  totalBytes: number;
}

export interface KeywordStat {
  word: string;
  count: number;
}

export interface VoiceStats {
  totalCount: number;
  transcribedCount: number;
  totalDurationSec: number;
  avgDurationSec: number;
}

export interface DialogAnalyticsDto {
  peerId: number | null;
  totalMessages: number;
  totalAttachments: number;
  totalSizeBytes: number;
  firstDate: number | null;
  lastDate: number | null;
  timeline: TimelinePoint[];
  heatmap: HeatmapCell[];
  participants: ParticipantStat[];
  attachmentBreakdown: AttachmentBreakdown[];
  voiceStats: VoiceStats;
  topKeywords: KeywordStat[];
}

export interface SyncProgressEvent {
  mode?: "dialogs" | "albums" | string;
  state: "idle" | "running" | "paused" | "stopping" | "stopped" | "completed" | "error";
  currentPeerId: number | null;
  currentPeerTitle: string | null;
  peerIndex: number;
  peerTotal: number;
  messagesSynced: number;
  filesQueued: number;
  filesDownloaded: number;
  filesSkipped: number;
  filesFailed: number;
  bytesDownloaded: number;
  etaSeconds: number | null;
}

export interface SyncLogEvent {
  level: string;
  message: string;
  timestamp: number;
}

export interface CaptchaPromptEvent {
  sid: string;
  img: string;
}

export interface ImportSummary {
  dialogsImported: number;
  messagesImported: number;
  attachmentsIndexed: number;
  warnings: string[];
}

export interface ImportProgressEvent {
  currentFile: string;
  processedFiles: number;
  totalFiles: number;
  messagesImported: number;
}

export interface ExportResult {
  path: string;
  itemsExported: number;
}

export interface VkRemoteAlbumDto {
  ownerId: number;
  albumId: number;
  ownerName: string;
  title: string;
  description: string;
  size: number;
  coverUrl: string | null;
  isSystem: boolean;
}

export interface VkAlbumsListResponse {
  ownerId: number;
  ownerName: string;
  items: VkRemoteAlbumDto[];
}

export interface ArchivedAlbumDto {
  ownerId: number;
  albumId: number;
  ownerName: string;
  title: string;
  description: string;
  size: number;
  downloadedCount: number;
  coverUrl: string | null;
  coverLocalPath: string | null;
  lastSyncedAt: number | null;
}

export interface AlbumPhotoDto {
  id: number;
  ownerId: number;
  albumId: number;
  photoId: number;
  date: number;
  text: string;
  width: number | null;
  height: number | null;
  url: string | null;
  localPath: string | null;
  sha256: string | null;
  sizeBytes: number | null;
  downloadStatus: string;
}

export interface DuplicateItemDto {
  sourceKind: "dialog" | "album" | string;
  itemId: number;
  ownerOrPeerId: number;
  containerTitle: string;
  localPath: string;
  sizeBytes: number;
  date: number | null;
}

export interface DuplicateGroupDto {
  sha256: string;
  sizeBytes: number;
  count: number;
  wastedBytes: number;
  items: DuplicateItemDto[];
}

export interface DuplicatesReportDto {
  totalGroups: number;
  totalDuplicateFiles: number;
  totalWastedBytes: number;
  groups: DuplicateGroupDto[];
}

export type AppView =
  | "sync"
  | "albums"
  | "explorer"
  | "voice"
  | "analytics"
  | "import"
  | "settings";
