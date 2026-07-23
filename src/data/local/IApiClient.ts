export type HttpMethod = "GET" | "POST" | "PATCH" | "DELETE";

export interface IApiClient {
  request<T>(method: HttpMethod, path: string, body?: unknown): Promise<T>;
}
