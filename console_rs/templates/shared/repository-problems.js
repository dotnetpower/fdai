// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

    // Why a code repository could not be connected or read, in words: code to [Korean, English].
    const REPO_PROBLEMS = {
      repository_name_invalid: ["저장소 이름이 맞지 않습니다. 예시와 같은 형식이나 브라우저 주소를 넣으세요.", "The repository name is not valid. Use the form of the example or the address from the browser."],
      repository_branch_invalid: ["브랜치 이름이 맞지 않습니다.", "The branch name is not valid."],
      repository_folder_invalid: ["폴더 이름이 맞지 않습니다.", "The folder name is not valid."],
      repository_token_missing: ["이 서비스의 읽기 토큰이 저장되어 있지 않습니다. 실행 환경 설정에서 먼저 저장하세요.", "No read token is saved for this service. Save it in the environment settings first."],
      repository_token_invalid: ["저장된 읽기 토큰을 쓸 수 없습니다. 다시 저장하세요.", "The saved read token cannot be used. Save it again."],
      repository_not_found: ["저장소를 찾지 못했습니다. 이름을 확인하세요. 비공개 저장소라면 읽기 토큰이 필요합니다.", "The repository was not found. Check its name. A private repository needs a read token."],
      repository_no_access: ["저장소를 읽을 권한이 없습니다. 읽기 토큰의 권한과 만료일을 확인하세요.", "FDAI may not read this repository. Check the rights and the end date of the read token."],
      repository_moved: ["저장소가 다른 주소로 옮겨졌습니다. 새 이름으로 다시 연결하세요.", "The repository has moved. Connect it again with its new name."],
      repository_limit_reached: ["서비스의 조회 한도에 닿았습니다. 잠시 후 다시 읽습니다. 읽기 토큰을 쓰면 한도가 늘어납니다.", "The service's request limit was reached. FDAI tries again later. A read token raises the limit."],
      repository_unreachable: ["저장소 서비스에 연결하지 못했습니다. 콘솔에서 나가는 네트워크가 막혀 있는지 확인하세요.", "The repository service did not answer. Check that the console's outbound network is open."],
      repository_branch_unknown: ["브랜치를 찾지 못했습니다.", "The branch was not found."],
      repository_empty: ["저장소가 비어 있습니다.", "The repository is empty."],
      repository_no_documents: ["읽을 Markdown 문서가 없습니다. 폴더를 확인하거나 코드도 읽기를 켜세요.", "There is no Markdown document to read. Check the folder, or let FDAI read the code too."],
      repository_too_large: ["파일이 너무 많아 목록을 다 읽지 못했습니다. 더 작은 저장소를 연결하세요.", "There are too many files to list. Connect a smaller repository."],
      repository_too_slow: ["읽는 데 너무 오래 걸려 멈췄습니다. 폴더를 지정해 다시 시도하세요.", "Reading took too long and was stopped. Choose a folder and try again."],
      repository_answer_unreadable: ["저장소 서비스의 답을 읽지 못했습니다.", "The answer of the repository service could not be read."],
      repository_already_connected: ["이미 연결된 저장소입니다.", "This repository is already connected."],
      repository_connection_limit: ["저장소는 12개까지 연결할 수 있습니다.", "Up to 12 repositories can be connected."],
      repository_document_limit: ["보관할 수 있는 문서 256건을 넘어 연결하지 않았습니다.", "Not connected, because more than 256 documents would be stored."],
      repository_connection_unknown: ["이미 연결이 해제된 저장소입니다.", "This repository is no longer connected."],
      repository_code_off: ["먼저 '코드 읽기 켜기'를 누르세요. 저장소의 파일을 읽어야 초안을 만들 수 있습니다.", "Choose \"Let the chat read the code\" first. The draft is made from the files of the repository."],
      repository_guide_role: ["안내 문서 초안은 운영자 이상의 역할이 만들 수 있습니다.", "Making a draft needs at least the operator role."],
      owner_role_required: ["저장소 연결은 소유자만 바꿀 수 있습니다.", "Only an owner can change repository connections."],
      insufficient_operator_role: ["저장소 연결은 소유자만 바꿀 수 있습니다.", "Only an owner can change repository connections."],
      operator_authentication_required: ["로그인이 만료되었습니다. 다시 로그인하세요.", "Your sign-in has ended. Sign in again."],
      console_may_not_write: ["이 콘솔은 읽기 전용이라 저장할 수 없습니다.", "This console is read only, so nothing was saved."],
    };
