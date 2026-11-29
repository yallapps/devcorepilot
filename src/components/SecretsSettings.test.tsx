import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import { beforeEach, describe, expect, it, vi } from "vitest";
import type { SecretInfo } from "../lib/types";

const s = (id: string, name: string, projectId: string | null): SecretInfo => ({ id, name, projectId, note: null, createdAt: "", updatedAt: "" });
const api = vi.hoisted(() => ({ secretsList: vi.fn(), secretSave: vi.fn(), secretDelete: vi.fn() }));
vi.mock("../lib/api", () => ({ api, errorMessage: String, isTauri: true }));

import { useApp } from "../stores/app";
import { TooltipProvider } from "./ui";
import { SecretsSettings, secretsFor } from "./SecretsSettings";

describe("secretsFor", () => {
  it("gives a project its own secrets over global ones with the same name", () => {
    const all = [s("1", "TOKEN", null), s("2", "OTHER", null), s("3", "TOKEN", "p1"), s("4", "ONLY_P2", "p2")];
    expect(secretsFor(all, "p1").map((x) => x.id)).toEqual(["2", "3"]);
    expect(secretsFor(all, null).map((x) => x.id)).toEqual(["2", "1"]);
  });
});

describe("SecretsSettings", () => {
  beforeEach(() => {
    vi.clearAllMocks();
    useApp.setState({ projects: [] });
  });

  it("lists names only and saves a new value to the keychain", async () => {
    api.secretsList.mockResolvedValue([s("1", "GITHUB_TOKEN", null)]);
    api.secretSave.mockResolvedValue(s("2", "NPM_TOKEN", null));
    render(<TooltipProvider><SecretsSettings /></TooltipProvider>);
    expect(await screen.findByText("GITHUB_TOKEN")).toBeInTheDocument();
    expect(screen.getByText(/value hidden/)).toBeInTheDocument();

    fireEvent.click(screen.getByRole("button", { name: /Add secret/ }));
    fireEvent.change(screen.getByLabelText("Secret name"), { target: { value: "9BAD" } });
    expect(screen.getByText(/not starting with a digit/)).toBeInTheDocument();
    fireEvent.change(screen.getByLabelText("Secret name"), { target: { value: "NPM_TOKEN" } });
    const value = screen.getByLabelText("Secret value");
    expect(value).toHaveAttribute("type", "password");
    fireEvent.change(value, { target: { value: "abc" } });
    fireEvent.click(screen.getByRole("button", { name: "Save in keychain" }));
    await waitFor(() => expect(api.secretSave).toHaveBeenCalledWith(null, "NPM_TOKEN", "abc", undefined));
  });

  it("warns that an API key variable can change billing", async () => {
    api.secretsList.mockResolvedValue([]);
    render(<TooltipProvider><SecretsSettings /></TooltipProvider>);
    fireEvent.click(await screen.findByRole("button", { name: /Add secret/ }));
    fireEvent.change(screen.getByLabelText("Secret name"), { target: { value: "ANTHROPIC_API_KEY" } });
    expect(screen.getByText(/API-key billing/)).toBeInTheDocument();
  });

  it("deletes only after confirmation", async () => {
    api.secretsList.mockResolvedValue([s("1", "GITHUB_TOKEN", null)]);
    api.secretDelete.mockResolvedValue(undefined);
    render(<TooltipProvider><SecretsSettings /></TooltipProvider>);
    fireEvent.click(await screen.findByLabelText("Delete GITHUB_TOKEN"));
    expect(api.secretDelete).not.toHaveBeenCalled();
    fireEvent.click(await screen.findByRole("button", { name: "Delete" }));
    await waitFor(() => expect(api.secretDelete).toHaveBeenCalledWith("1"));
  });
});
